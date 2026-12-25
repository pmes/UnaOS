//! CHARTER: Vug (CODEX §2, 3D) — shared-core: the root where a round neck stands on a ball, and the mouth of a hole through one, rounded
//! (ROOT-ON-BALL, LEDGER SR1932), its line running through the ball's middle.
//!
//! Everything there is turned about the neck's line, so the blend is a torus: a ball of radius r that rolls round the corner touches the wall and the
//! big ball, its middle r off the wall and R + r (outside, at a root) or R - r (inside, at a mouth) from the big ball's middle. The corner between the
//! three is a ring, joined on at a root and taken off at a mouth by THE boolean, as RIM-OPENED (SR1752) does for a flat and a wall. Its other two sides
//! lie on the body's own and are gone when it is sewn; one that is left means the ring ran on past the corner, and the rounding is refused.

use super::*;
use crate::boolean::{difference, union};
use crate::names::EdgeRef;
use geom_core::Arc2;
use sketch_core::{Edge as Seg, EntityId, Loop as Ring2, Profile};

/// The rim: the ball's middle and radius, the wall's line from there toward the rim, its radius, whether it is a hole's; and the words of its faces.
#[derive(Clone)]
pub(super) struct Root {
    o: Vec3,
    big: f64,
    d: Vec3,
    a: f64,
    hole: bool,
    of: [Source; 2],
    id: Id,
}

impl Root {
    pub(super) fn same(&self, m: &Root, tol: Tol) -> bool {
        self.o.dist(m.o) <= tol.lin && self.d.dot(m.d) > 0.0 && self.d.cross(m.d).mag() <= tol.ang && libm::fabs(self.a - m.a) <= tol.lin && self.of == m.of
    }
}

/// The root edge `e` is, or is a seam's piece of: the whole circle where a wall about a line through a ball's middle meets it.
pub(super) fn root(b: &Brep, e: u32, tol: Tol) -> Option<Root> {
    let ed = &b.edges[e as usize];
    let Curve::Circle { f: cf, r } = ed.curve else { return None };
    if ed.v[0] != ed.v[1] && turn_of(b, ed.id, tol).is_empty() {
        return None;
    }
    let fs: Vec<u32> = b.coedges.iter().filter(|c| c.edge == e).map(|c| b.loops[c.loop_ as usize].face).collect();
    let &[p, q] = &fs[..] else { return None };
    let (s, w) = match (kind_of(b, p), kind_of(b, q)) {
        (SurfaceKind::Sphere, SurfaceKind::Cylinder) => (p, q),
        (SurfaceKind::Cylinder, SurfaceKind::Sphere) => (q, p),
        _ => return None,
    };
    let (Surface::Sphere { f, r: big }, Surface::Cylinder { f: g, .. }) = (b.faces[s as usize].surface, b.faces[w as usize].surface) else { return None };
    let d = (cf.o - f.o).normalize().ok()?;
    // A solid ball, not a hollow's wall; a neck runs out from it, a hole in.
    if b.faces[s as usize].reversed || d.cross(g.z).mag() > tol.ang {
        return None;
    }
    let hole = b.faces[w as usize].reversed;
    let uv = b.faces[w as usize].uv?;
    let (v, mid) = (g.local(cf.o).2, (uv.v0 + uv.v1) * 0.5);
    let out = (mid - v) * g.z.dot(d) > 0.0;
    (out != hole).then(|| Root { o: f.o, big, d, a: r, hole, of: [s, w].map(|f| b.faces[f as usize].src.clone()), id: ed.id })
}

/// The entity the blend is swept from.
const BLEND: u32 = 2;

pub(super) fn rounded(b: &Brep, m: &Root, r: f64, tol: Tol) -> Result<Brep, Refusal> {
    let big = if m.hole { m.big - r } else { m.big + r };
    let too = |max: f64| Refusal::RadiusTooLarge { edge: m.id, max };
    // The rolling ball's middle: a + r from the line, `big` from the ball's. At a mouth the two leave none past half the ball's own margin.
    if m.hole && r > (m.big - m.a) * 0.5 - tol.lin {
        return Err(too((m.big - m.a) * 0.5));
    }
    // The wall is whole from the rim no farther than its nearest other edge: the rolling ball touches it at s, below.
    let rim = libm::sqrt((m.big - m.a) * (m.big + m.a));
    let wall = wall_of(b, m, tol).ok_or(Refusal::BadRef { what: "a ball's rim" })?;
    // The blend is a torus only where the wall's line runs through the ball's middle, as near as the edge was taken for a circle (surface.rs).
    let round = b.faces[wall as usize].surface;
    crate::surface::through_middle(&Surface::Sphere { f: Frame { o: m.o, ..*round.frame() }, r: m.big }, &round, &[m.o + m.d * rim + side(b, m, tol)? * m.a], tol)?;
    let long = crate::trim::whole_from(b, wall, b.faces[wall as usize].surface.frame().local(m.o + m.d * rim).2, tol)?;
    let max = if m.hole {
        let end = (rim - long).max(0.0);
        ((m.big - m.a) - end * end / (m.big + m.a)) * 0.5
    } else {
        ((rim + long) * (rim + long) / (m.big - m.a) - (m.big + m.a)) * 0.5
    };
    if r > max - tol.lin {
        return Err(too(max));
    }
    let c = Vec2::new(m.a + r, libm::sqrt((big - m.a - r) * (big + m.a + r)));
    // The corner in the half-plane (off the line, along it).
    let p = Vec2::new(m.a, rim);
    let q = c * (m.big / big);
    let s = Vec2::new(m.a, c.y);
    let arc = |o: Vec2, r: f64, from: Vec2, to: Vec2, k: u32| {
        let ang = |x: Vec2| libm::atan2(x.y - o.y, x.x - o.x);
        let start = ang(from);
        Seg::Arc { arc: Arc2 { centre: o, radius: r, start, sweep: libm::remainder(ang(to) - start, TAU) }, src: EntityId(k) }
    };
    let line = |from: Vec2, to: Vec2| Seg::Line { from, to, src: EntityId(1) };
    // Counter-clockwise: at a root the wall's end s stands over the rim p and q beside it; at a mouth s lies under it.
    let edges = if m.hole {
        vec![line(p, s), arc(c, r, s, q, BLEND), arc(Vec2::ZERO, m.big, q, p, 0)]
    } else {
        vec![arc(Vec2::ZERO, m.big, p, q, 0), arc(c, r, q, s, BLEND), line(s, p)]
    };
    let x = side(b, m, tol)?;
    let half = Frame::new(m.o, x.cross(m.d), x)?;
    let ring = crate::build::revolve(&Profile { outer: Ring2 { edges, area: 1.0 }, holes: Vec::new() }, &half, Vec2::ZERO, Vec2::new(0.0, 1.0), TAU, tol)?;
    let mut out = if m.hole { difference(b, &ring, tol) } else { union(b, &ring, tol) }?;
    let mut key = m.of.clone();
    key.sort();
    let src = Source::Blend { op: OpKind::Fillet, edge: Box::new(EdgeRef { faces: key.clone(), ends: None }) };
    let from = u32::try_from(m.id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
    for fi in 0..out.faces.len() {
        let Source::Operand { k: 1, of } = &out.faces[fi].src else { continue };
        if !matches!(**of, Source::Swept { entity: EntityId(BLEND), .. }) {
            return Err(Refusal::RimBlocked { edge: m.id, by: opened::beside(&out, fi as u32, &key).map_or(m.id, |k| opened::was(b, &out, k)) });
        }
        out.faces[fi].src = src.clone();
        out.faces[fi].name = Name { op: OpKind::Fillet, role: Role::Blend, a: from, b: 0 };
    }
    if out.solids.len() != b.solids.len() {
        return Err(too(r));
    }
    crate::pattern::unwrap_first(&mut out);
    Ok(out)
}

/// The wall that ends on the rim, found by its geometry: a boolean before this one mints every Id anew, and a wall in two pieces has one word.
fn wall_of(b: &Brep, m: &Root, tol: Tol) -> Option<u32> {
    let c = m.o + m.d * libm::sqrt((m.big - m.a) * (m.big + m.a));
    (0..b.faces.len() as u32).find(|&f| {
        kind_of(b, f) == SurfaceKind::Cylinder
            && b.faces[f as usize].src == m.of[1]
            && b.face_loops(f).flat_map(|l| &b.loops[l as usize].coedges).any(|&k| match &b.edges[b.coedges[k as usize].edge as usize].curve {
                Curve::Circle { f, r } => f.o.dist(c) <= tol.lin && libm::fabs(r - m.a) <= tol.lin,
                _ => false,
            })
    })
}

/// A direction square to the neck's line, where the ring's seam stands: on the wall's own where that is whole (two whole bands of one round are joined
/// seam on seam), else as far round from every corner on the rim as there is.
fn side(b: &Brep, m: &Root, tol: Tol) -> Result<Vec3, Refusal> {
    if let Some((f, uv)) = wall_of(b, m, tol).filter(|&f| !crate::trim::is_cut(b, f)).and_then(|f| Some((&b.faces[f as usize], b.faces[f as usize].uv?))) {
        let g = f.surface.frame();
        return Ok(g.x * libm::cos(uv.u0) + g.y * libm::sin(uv.u0));
    }
    let hint = if libm::fabs(m.d.x) < 0.9 { Vec3::X } else { Vec3::Y };
    let f = Frame::new(m.o, m.d, hint)?;
    let mut at: Vec<f64> = b.vertices.iter().map(|v| f.local(v.p)).filter(|p| p.2 > 0.0 && libm::fabs(libm::hypot(p.0, p.1) - m.a) <= tol.lin).map(|p| wrap(libm::atan2(p.1, p.0))).collect();
    at.sort_by(f64::total_cmp);
    let n = at.len();
    let (mut best, mut wide) = (0.0, 0.0);
    for i in 0..n {
        let gap = if i + 1 < n { at[i + 1] - at[i] } else { at[0] + TAU - at[i] };
        if gap > wide {
            (best, wide) = (at[i] + gap * 0.5, gap);
        }
    }
    Ok(f.x * libm::cos(best) + f.y * libm::sin(best))
}
