//! CHARTER: Vug (CODEX §2, 3D) — shared-core: a straight edge between a flat and a round face, along the round's own line, rounded or chamfered (ROOT-ON-ROUND,
//! LEDGER SR1938): the root of a rod's web on its eye, the lip of a slot down a shaft.
//!
//! A ball of radius r that rolls along the corner touches both: its middle is r off the flat and R + r or R - r off the round's line, and moves along a straight
//! one. So the blend is a plain round, and the corner between flat, round and blend a prism as long as the edge, joined on at an inside edge and taken off at an
//! outside one by THE boolean, as RIM-OPENED (SR1752) does with a ring. Its other two sides lie on the body's own and are gone when it is sewn; its ends lie on
//! the square flats the edge ends on. A side that is left means that the corner ran on past the flat or the round, or into something: refused, with the largest
//! size that does not, found by halving, at most [`TRIALS`] booleans more.

use super::*;
use crate::boolean::{difference, union};
use crate::names::EdgeRef;
use geom_core::Arc2;
use sketch_core::{Edge as Seg, EntityId, Loop as Ring2, Profile};

/// The most corners tried to find the largest that fits: enough to come from a metre down to a micron, and then to a tenth of one.
const TRIALS: usize = 40;

/// The edge: its two ends, the words of its flat and its round, and its Id.
#[derive(Clone)]
pub(super) struct Along {
    ends: [Vec3; 2],
    of: [Source; 2],
    id: Id,
}

/// The edge `e` is, when it is one: straight, between a flat and a round whose line it runs along, that meet at an angle, each end on flats square to it.
pub(super) fn along(b: &Brep, e: u32, tol: Tol) -> Option<Along> {
    let ed = &b.edges[e as usize];
    let Curve::Line { dir, .. } = ed.curve else { return None };
    let (p, w) = sides(b, e)?;
    let g = *b.faces[w as usize].surface.frame();
    if g.z.cross(dir).mag() > tol.ang || ed.v[0] == ed.v[1] {
        return None;
    }
    let ends = ed.v.map(|v| b.vertices[v as usize].p);
    let radial = (ends[0] - g.o) - g.z * (ends[0] - g.o).dot(g.z);
    // A flat that touches the round there makes no corner.
    if plane_frame(&b.faces[p as usize])?.z.cross(radial.normalize().ok()?).mag() <= tol.ang {
        return None;
    }
    let square = |v: u32| {
        b.coedges.iter().filter(|c| b.edges[c.edge as usize].v.contains(&v)).map(|c| b.loops[c.loop_ as usize].face).filter(|&f| f != p && f != w).all(|f| {
            kind_of(b, f) == SurfaceKind::Plane && plane_frame(&b.faces[f as usize]).is_some_and(|x| x.z.cross(dir).mag() <= tol.ang)
        })
    };
    ed.v.iter().all(|&v| square(v)).then(|| Along { ends, of: [p, w].map(|f| b.faces[f as usize].src.clone()), id: ed.id })
}

/// The flat and the round beside edge `e`.
fn sides(b: &Brep, e: u32) -> Option<(u32, u32)> {
    let fs: Vec<u32> = b.coedges.iter().filter(|c| c.edge == e).map(|c| b.loops[c.loop_ as usize].face).collect();
    let &[p, q] = &fs[..] else { return None };
    match (kind_of(b, p), kind_of(b, q)) {
        (SurfaceKind::Plane, SurfaceKind::Cylinder) => Some((p, q)),
        (SurfaceKind::Cylinder, SurfaceKind::Plane) => Some((q, p)),
        _ => None,
    }
}

/// The entity the blend is swept from.
const BLEND: u32 = 2;

/// The corner of size `kind`, and whether the edge is an outside one. `None`: no ball of that size touches both.
fn corner(b: &Brep, e: u32, kind: Kind, tol: Tol) -> Result<Option<(Brep, bool)>, Refusal> {
    let bad = Refusal::BadRef { what: "fillet edge" };
    let (p, w) = sides(b, e).ok_or(bad)?;
    let ed = &b.edges[e as usize];
    let Surface::Cylinder { f: g, r: big } = b.faces[w as usize].surface else { return Err(bad) };
    let [v0, v1] = ed.v.map(|v| b.vertices[v as usize].p);
    let d = v1 - v0;
    let t = d.normalize()?;
    // The plane square to the edge at its start: the round's line, then the edge at (R, 0).
    let o = g.o + g.z * (v0 - g.o).dot(g.z);
    let x = (v0 - o - t * (v0 - o).dot(t)).normalize()?;
    let fr = Frame { o, x, y: t.cross(x), z: t };
    let n = plane_frame(&b.faces[p as usize]).ok_or(bad)?.z;
    let n = Vec2::new(n.dot(fr.x), n.dot(fr.y));
    let boss = if b.faces[w as usize].reversed { -1.0 } else { 1.0 };
    // Into each face, square to the edge: n x (the way its loop runs).
    let into = |f: u32, n: Vec2| {
        let c = b.coedges.iter().find(|c| c.edge == e && b.loops[c.loop_ as usize].face == f)?;
        let s = if c.reversed { -1.0 } else { 1.0 };
        Some(Vec2::new(n.y * s, -n.x * s))
    };
    let (a, c) = (into(p, n).ok_or(bad)?, into(w, Vec2::new(boss, 0.0)).ok_or(bad)?);
    let convex = n.dot(c) < 0.0;
    let s = if convex { -1.0 } else { 1.0 };
    let edge = Vec2::new(big, 0.0);
    // The angle about the round's line, counted into its face.
    let turn = |q: Vec2| libm::atan2(q.y, q.x) * c.y.signum();
    let (on_flat, on_round, middle) = match kind {
        Kind::Chamfer { d1, d2 } => {
            if d2 >= 2.0 * big {
                return Ok(None);
            }
            let u = 2.0 * libm::asin(d2 / (2.0 * big)) * c.y.signum();
            (edge + a * d1, Vec2::new(big * libm::cos(u), big * libm::sin(u)), None)
        }
        Kind::Fillet { r } => {
            // The middle: m = edge + s r n + h a, |m| = R + boss s r, the nearest h that touches both faces on their own sides.
            let (from, far) = (edge + n * (s * r), big + boss * s * r);
            let k = from.dot(a);
            let under = k * k - from.dot(from) + far * far;
            if !(far > tol.lin) || under < 0.0 {
                return Ok(None);
            }
            let root = libm::sqrt(under);
            let touch = [-k - root, -k + root].into_iter().filter(|&h| h > tol.lin).map(|h| (edge + a * h, from + a * h)).find(|x| turn(x.1) > 0.0);
            let Some((q, m)) = touch else { return Ok(None) };
            (q, m * (big / far), Some((m, r)))
        }
    };
    let arc = |o: Vec2, r: f64, from: Vec2, to: Vec2, k: u32| {
        let ang = |x: Vec2| libm::atan2(x.y - o.y, x.x - o.x);
        let start = ang(from);
        Seg::Arc { arc: Arc2 { centre: o, radius: r, start, sweep: libm::remainder(ang(to) - start, TAU) }, src: EntityId(k) }
    };
    let line = |from: Vec2, to: Vec2, k: u32| Seg::Line { from, to, src: EntityId(k) };
    let blend = |from: Vec2, to: Vec2| middle.map_or_else(|| line(from, to, BLEND), |(m, r)| arc(m, r, from, to, BLEND));
    let edges = if (on_flat - edge).cross(on_round - edge) > 0.0 {
        vec![line(edge, on_flat, 0), blend(on_flat, on_round), arc(Vec2::ZERO, big, on_round, edge, 1)]
    } else {
        vec![arc(Vec2::ZERO, big, edge, on_round, 1), blend(on_round, on_flat), line(on_flat, edge, 0)]
    };
    let prism = crate::build::extrude(&Profile { outer: Ring2 { edges, area: 1.0 }, holes: Vec::new() }, &fr, t, d.mag(), tol)?;
    Ok(Some((prism, convex)))
}

/// The body with a corner worked; or the face of it that is in the way, if one is; or what refused.
pub(super) type Piece = Result<Result<Brep, Option<Id>>, Refusal>;

/// The body with the corner worked, or the face of it beside a side that is left where none should be; `None` for no corner of that size, or a body in two.
fn worked(b: &Brep, m: &Along, e: u32, kind: Kind, tol: Tol) -> Piece {
    let Some((prism, convex)) = corner(b, e, kind, tol)? else { return Ok(Err(None)) };
    let mut out = if convex { difference(b, &prism, tol) } else { union(b, &prism, tol) }?;
    let mut key = m.of.clone();
    key.sort();
    let op = if let Kind::Fillet { .. } = kind { OpKind::Fillet } else { OpKind::Chamfer };
    let src = Source::Blend { op, edge: Box::new(EdgeRef { faces: key.clone(), ends: None }) };
    let from = u32::try_from(m.id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
    for fi in 0..out.faces.len() {
        let Source::Operand { k: 1, of } = &out.faces[fi].src else { continue };
        if !matches!(**of, Source::Swept { entity: EntityId(BLEND), .. }) {
            return Ok(Err(opened::beside(&out, fi as u32, &key).map(|k| opened::was(b, &out, k))));
        }
        out.faces[fi].src = src.clone();
        out.faces[fi].name = Name { op, role: Role::Blend, a: from, b: 0 };
    }
    if out.solids.len() != b.solids.len() {
        return Ok(Err(None));
    }
    crate::pattern::unwrap_first(&mut out);
    Ok(Ok(out))
}

/// The edge rounded or chamfered (module doc).
pub(super) fn eased(b: &Brep, m: &Along, kind: Kind, tol: Tol) -> Result<Brep, Refusal> {
    // Found by its ends and its faces' words: a boolean before this one mints every Id anew.
    let same = |e: &u32| along(b, *e, tol).is_some_and(|x| x.of == m.of && (0..2).any(|i| x.ends[0].dist(m.ends[i]) <= tol.lin && x.ends[1].dist(m.ends[1 - i]) <= tol.lin));
    let e = (0..b.edges.len() as u32).find(same).ok_or(Refusal::Contact { what: "fillet regions meet", a: m.id, b: m.id })?;
    eased_by(m.id, kind, &|k| worked(b, m, e, k, tol))
}

/// What `work` gives for `kind`; and where that does not fit, the largest size of its shape that does, found by at most [`TRIALS`] more. WEB-FOOT (LEDGER SR1989) asks
/// it too.
pub(super) fn eased_by(id: Id, kind: Kind, work: &dyn Fn(Kind) -> Piece) -> Result<Brep, Refusal> {
    let left = match work(kind) {
        Ok(Ok(out)) => return Ok(out),
        other => other,
    };
    let part = |x: f64| match kind {
        Kind::Fillet { r } => (r * x, Kind::Fillet { r: r * x }),
        Kind::Chamfer { d1, d2 } => (d1 * x, Kind::Chamfer { d1: d1 * x, d2: d2 * x }),
    };
    // Halved down to one that does, then up between it and the last that does not, to a tenth of a micron.
    let (mut lo, mut hi, mut most) = (0.0, 1.0, None);
    for _ in 0..TRIALS {
        if part(hi - lo).0 <= 1e-4 {
            break;
        }
        let x = (lo + hi) * 0.5;
        if matches!(work(part(x).1), Ok(Ok(_))) {
            (lo, most) = (x, Some(x));
        } else {
            hi = x;
        }
    }
    Err(match (most, left) {
        (Some(x), _) => Refusal::RadiusTooLarge { edge: id, max: part(x).0 },
        // None at all: what stands in the way, or what the shape itself says.
        (None, Ok(Err(Some(by)))) => Refusal::RimBlocked { edge: id, by },
        (None, Ok(_)) => Refusal::Unsupported(if let Kind::Fillet { .. } = kind { NO_ROOM } else { FILLET_CUT }),
        (None, Err(e)) => e,
    })
}

/// No ball touches both faces beside the edge.
pub const NO_ROOM: &str = "no rounding fits in that corner between the flat and the round face; leave it square";
