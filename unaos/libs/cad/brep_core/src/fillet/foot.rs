//! CHARTER: Vug (CODEX §2, 3D) — shared-core: the edges the edge road refuses for what stands at their ends, rounded or chamfered by THE boolean (WEB-FOOT, LEDGER
//! SR1989): the foot of a web that runs into a round boss, the side of a block whose ends lean, the foot of a curved vane.
//!
//! An edge here is straight between two flats, or an arc between a flat and the round wall about its own axis. The corner between its two faces and the blend is a
//! prism, or a sector of a ring, joined on at an inside edge and taken off at an outside one, as ROOT-ON-ROUND (SR1938) does along a round. With a and c the unit
//! directions into the two faces, square to the edge, phi the angle between them: a ball of radius r touches them r / tan(phi / 2) out, its middle stands
//! r / sin(phi / 2) along their bisector, so a straight edge's blend is a plain round and an arc's a ring.
//!
//! THE ENDS ([`End`]), each by the one other face there:
//! - it stands across the way of an inside edge (a boss): the prism runs on into it, by [`REACH`] times the setback, doubled at most [`LENGTHS`] times, until nothing
//!   of it but the blend is left outside;
//! - it is a flat: the prism is cut off in that flat, square or leaning (an arc's only where it holds the axis);
//! - or another listed edge of the same flat goes on from there: smoothly, and both end square to it; or at a corner, and both are cut off in the plane that halves
//!   it, where two rounds of one size meet in an ellipse (CHAIN-MITRE, SR1690).
//! Edges that go on from each other are worked as one tool.
//!
//! WHAT IS TAKEN. Of the tool nothing is left in the result but one blend an edge: a side that is left means that it ran past a face, or into something, or through a
//! wall and out behind it. The road is asked only after the edge road has refused, so what that builds it builds as it did.

use super::along::{Piece, eased_by};
use super::*;
use crate::boolean::{difference, union};
use crate::classify::outward;
use crate::names::EdgeRef;
use geom_core::Arc2;
use sketch_core::{Edge as Seg, EntityId, Loop as Ring2, Profile};

/// The first length a prism runs on into what stands at its end, in setbacks, and how many times it is doubled.
const REACH: f64 = 0.125;
pub(super) const LENGTHS: u32 = 8;
/// How far behind its wall the part of a ring's sector that runs on stands, in setbacks.
const BEHIND: f64 = 0.25;

/// A round and a straight edge of one flat, listed together, at a corner.
pub const ROUND_AND_STRAIGHT: &str = "a round edge and a straight one meet at a corner there, and the two are not rounded or chamfered together yet; ease the round one by itself, and \
                                      leave the straight one square";
/// An edge that runs into a rounding made before it.
pub const THIRD_ROUNDING: &str = "that edge runs into a rounding made before it, and three roundings do not meet in one corner yet; leave one of the two square";

/// The entity a tool's face is swept from: three to an edge, its flat's side, its wall's, and the blend.
const KINDS: u32 = 3;
const BLEND: u32 = 2;

/// How the tool ends at one end of an edge (module doc).
#[derive(Clone, Copy, Debug)]
enum End {
    /// Square, where the next listed edge goes on smoothly.
    On,
    Into,
    /// In the flat through `o`, its normal `n` away from the edge.
    Flat { o: Vec3, n: Vec3 },
}

/// One listed edge: its faces (the first takes a chamfer's d1), the way it runs at its start, into each face there, and its ends.
struct Leg {
    e: u32,
    id: Id,
    faces: [u32; 2],
    into: [Vec3; 2],
    convex: bool,
    ends: [End; 2],
}

/// The faces round vertex `v`, each once.
fn round(b: &Brep, v: u32) -> Vec<u32> {
    let mut fs: Vec<u32> = b.coedges.iter().filter(|c| b.edges[c.edge as usize].v.contains(&v)).map(|c| b.loops[c.loop_ as usize].face).collect();
    fs.sort_unstable();
    fs.dedup();
    fs
}

/// The way out of edge `e` past its end `j`.
fn past(b: &Brep, e: u32, j: usize) -> Option<Vec3> {
    let ed = &b.edges[e as usize];
    let d = ed.curve.tangent(if j == 0 { ed.t0 } else { ed.t1 })?.normalize().ok()?;
    Some(if j == 0 { -d } else { d })
}

/// The flat and the wall of edge `e`, the flat `on` first where it is one of them: two flats beside a straight edge, or a flat and the round wall about an arc's axis.
fn sides(b: &Brep, e: u32, on: Option<u32>, tol: Tol) -> Option<[u32; 2]> {
    let ed = &b.edges[e as usize];
    let mut us: Vec<(bool, u32)> = b.coedges.iter().filter(|c| c.edge == e).map(|c| (c.reversed, b.loops[c.loop_ as usize].face)).collect();
    us.sort_unstable();
    let &[(_, f), (_, g)] = &us[..] else { return None };
    let flat = |f: u32| plane_frame(&b.faces[f as usize]);
    if f == g || ed.v[0] == ed.v[1] {
        return None;
    }
    match &ed.curve {
        Curve::Line { .. } if flat(f).is_some() && flat(g).is_some() => Some(if on == Some(g) { [g, f] } else { [f, g] }),
        Curve::Circle { f: cf, .. } => {
            let [p, w] = if flat(f).is_some() { [f, g] } else { [g, f] };
            let s = match b.faces[w as usize].surface {
                Surface::Cylinder { f, .. } | Surface::Cone { f, .. } => f,
                _ => return None,
            };
            let (x, y, _) = s.local(cf.o);
            (flat(p)?.z.cross(cf.z).mag() <= tol.ang && s.z.cross(cf.z).mag() <= tol.ang && libm::hypot(x, y) <= tol.lin).then_some([p, w])
        }
        _ => None,
    }
}

/// The unit way into face `f` from the start of edge `e`, square to it.
fn into(b: &Brep, e: u32, f: u32) -> Option<Vec3> {
    let ed = &b.edges[e as usize];
    let c = b.coedges.iter().find(|c| c.edge == e && b.loops[c.loop_ as usize].face == f)?;
    let d = ed.curve.tangent(ed.t0)?.normalize().ok()?;
    let n = outward(&b.faces[f as usize], ed.curve.point(ed.t0)).ok()?;
    n.cross(if c.reversed { -d } else { d }).normalize().ok()
}

/// End `j` of `leg`'s edge, among the listed edges `es`.
fn end(b: &Brep, es: &[u32], e: u32, faces: [u32; 2], convex: bool, j: usize, tol: Tol) -> Option<End> {
    let ed = &b.edges[e as usize];
    let v = ed.v[j];
    let (p, d) = (b.vertices[v as usize].p, past(b, e, j)?);
    let fs = round(b, v);
    let next: Vec<u32> = es.iter().copied().filter(|&x| x != e && b.edges[x as usize].v.contains(&v)).collect();
    if let [x] = next[..] {
        let away = -past(b, x, if b.edges[x as usize].v[0] == v { 0 } else { 1 })?;
        if fs.len() != 3 || !sides(b, x, None, tol)?.contains(&faces[0]) {
            return None;
        }
        if d.dot(away) > 0.0 && d.cross(away).mag() <= tol.ang {
            return Some(End::On);
        }
        let straight = |e: u32| matches!(b.edges[e as usize].curve, Curve::Line { .. });
        return (straight(e) && straight(x)).then_some(End::Flat { o: p, n: (away + d).normalize().ok()? });
    }
    let others: Vec<u32> = fs.into_iter().filter(|f| !faces.contains(f)).collect();
    let ([x], true) = (&others[..], next.is_empty()) else { return None };
    let n = outward(&b.faces[*x as usize], p).ok()?;
    let o = n.dot(d);
    if !convex && o < -tol.ang {
        return Some(End::Into);
    }
    let holds = matches!(ed.curve, Curve::Line { .. }) || n.cross(d).mag() <= tol.ang;
    (kind_of(b, *x) == SurfaceKind::Plane && holds && libm::fabs(o) > tol.ang).then(|| End::Flat { o: p, n: n * o.signum() })
}

/// The listed edges that go on from one another, each run worked as one tool; `None` when one of them is not this road's, or none of them needs it.
fn runs(b: &Brep, es: &[u32], tol: Tol) -> Option<Vec<Vec<Leg>>> {
    let mut left = es.to_vec();
    let mut out = Vec::new();
    while let Some(first) = left.pop() {
        let mut run = vec![first];
        while let Some(i) = left.iter().position(|x| run.iter().any(|y| b.edges[*x as usize].v.iter().any(|v| b.edges[*y as usize].v.contains(v)))) {
            run.push(left.swap_remove(i));
        }
        let own = |e: u32| sides(b, e, None, tol);
        // A run lies round one flat.
        let on = if run.len() > 1 { own(run[0])?.into_iter().find(|f| run.iter().all(|&e| own(e).is_some_and(|s| s.contains(f)))) } else { None };
        if run.len() > 1 && on.is_none() {
            return None;
        }
        let mut legs = Vec::new();
        for &e in &run {
            let faces = sides(b, e, on, tol)?;
            let dirs = [into(b, e, faces[0])?, into(b, e, faces[1])?];
            let fold = outward(&b.faces[faces[0] as usize], b.edges[e as usize].curve.point(b.edges[e as usize].t0)).ok()?.dot(dirs[1]);
            if libm::fabs(fold) <= tol.ang {
                return None;
            }
            let convex = fold < 0.0;
            let ends = [end(b, &run, e, faces, convex, 0, tol)?, end(b, &run, e, faces, convex, 1, tol)?];
            legs.push(Leg { e, id: b.edges[e as usize].id, faces, into: dirs, convex, ends });
        }
        if legs.iter().any(|l| l.convex != legs[0].convex) {
            return None;
        }
        out.push(legs);
    }
    Some(out)
}

/// Whether the edge road could not have taken this edge: an arc, a wall that leans, an end on something that is not a flat square to it.
fn asks(b: &Brep, l: &Leg, tol: Tol) -> bool {
    let square = |j: usize| match l.ends[j] {
        End::On => true,
        End::Into => false,
        End::Flat { n, .. } => past(b, l.e, j).is_some_and(|d| n.cross(d).mag() <= tol.ang),
    };
    matches!(b.edges[l.e as usize].curve, Curve::Circle { .. }) || libm::fabs(l.into[0].dot(l.into[1])) > tol.ang || !square(0) || !square(1)
}

/// The corner between the ways `a` and `c` at `at`, worked by `kind`: its outline, counter-clockwise, and how far it reaches. `back`: its wall's side that far behind the wall.
fn outline(at: Vec2, a: Vec2, c: Vec2, kind: Kind, k: u32, back: f64) -> Result<(Profile, f64), Refusal> {
    let half = libm::acos(a.dot(c).clamp(-1.0, 1.0)) * 0.5;
    let (da, dc, middle) = match kind {
        Kind::Chamfer { d1, d2 } => (d1, d2, None),
        Kind::Fillet { r } => (r / libm::tan(half), r / libm::tan(half), Some((at + (a + c).normalize()? * (r / libm::sin(half)), r))),
    };
    let (p, q) = (at + a * da, at + c * dc);
    let id = |x: u32| EntityId(k * KINDS + x);
    let line = |from: Vec2, to: Vec2, x: u32| Seg::Line { from, to, src: id(x) };
    let blend = |from: Vec2, to: Vec2| match middle {
        None => line(from, to, BLEND),
        Some((m, r)) => {
            let ang = |x: Vec2| libm::atan2(x.y - m.y, x.x - m.x);
            Seg::Arc { arc: Arc2 { centre: m, radius: r, start: ang(from), sweep: libm::remainder(ang(to) - ang(from), TAU) }, src: id(BLEND) }
        }
    };
    let (at2, q2) = (at - a * back, q - a * back);
    let edges = match (a.cross(c) > 0.0, back > 0.0) {
        (true, false) => vec![line(at, p, 0), blend(p, q), line(q, at, 1)],
        (false, false) => vec![line(at, q, 1), blend(q, p), line(p, at, 0)],
        (true, true) => vec![line(at2, p, 0), blend(p, q), line(q, q2, 1), line(q2, at2, 1)],
        (false, true) => vec![line(at2, q2, 1), line(q2, q, 1), blend(q, p), line(p, at2, 0)],
    };
    Ok((Profile { outer: Ring2 { edges, area: 1.0 }, holes: Vec::new() }, da.max(dc)))
}

/// The tool of one edge, its `k`-th source; a prism, or a sector of a ring, run on by `reach` into what stands at its ends.
fn tool(b: &Brep, l: &Leg, kind: Kind, reach: f64, k: u32, tol: Tol) -> Result<Brep, Refusal> {
    let ed = &b.edges[l.e as usize];
    if let Curve::Circle { f, r } = &ed.curve {
        let r = *r;
        // The half-plane through the axis and the edge's own start.
        let rho = f.x * libm::cos(ed.t0) + f.y * libm::sin(ed.t0);
        let flat = |d: Vec3| Vec2::new(d.dot(rho), d.dot(f.z));
        let (a, c) = (flat(l.into[0]), flat(l.into[1]));
        let sector = |back: f64, t0: f64, turn: f64| {
            let (p, far) = outline(Vec2::new(r, 0.0), a, c, kind, k, back)?;
            let x = f.x * libm::cos(t0) + f.y * libm::sin(t0);
            crate::build::revolve(&p, &Frame { o: f.o, x, y: f.z, z: x.cross(f.z) }, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), turn, tol).map(|s| (s, far))
        };
        let (mut out, far) = sector(0.0, ed.t0, ed.t1 - ed.t0)?;
        // What runs on lies on no more of the wall than there is: behind it, in the metal.
        for (j, from) in [ed.t0 - reach / r, ed.t1].into_iter().enumerate() {
            if let End::Into = l.ends[j] {
                out = union(&out, &sector(far * BEHIND, from, reach / r)?.0, tol)?;
            }
        }
        return Ok(out);
    }
    let [v0, v1] = ed.v.map(|v| b.vertices[v as usize].p);
    let t = (v1 - v0).normalize()?;
    let x = l.into[0];
    let fr = Frame { o: v0, x, y: t.cross(x), z: t };
    let (p, far) = outline(Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(l.into[1].dot(fr.x), l.into[1].dot(fr.y)), kind, k, 0.0)?;
    let on = |j: usize| match l.ends[j] {
        End::On => 0.0,
        End::Into => reach,
        End::Flat { n, .. } => {
            let c = libm::fabs(n.dot(t));
            if n.cross(t).mag() <= tol.ang { 0.0 } else { far * (1.0 + libm::sqrt(1.0 - c * c) / c) }
        }
    };
    let (a, c) = (on(0), on(1));
    let long = v0.dist(v1) + a + c;
    let mut out = crate::build::extrude(&p, &Frame { o: v0 - t * a, ..fr }, t, long, tol)?;
    for (j, more) in [a, c].into_iter().enumerate() {
        let (End::Flat { o, n }, true) = (l.ends[j], more > 0.0) else { continue };
        // What stands past the flat, a block that holds all of it.
        let w = 4.0 * (far + more);
        let q = [(-w, -w), (w, -w), (w, w), (-w, w)].map(|(x, y)| Vec2::new(x, y));
        let edges = (0..4).map(|i| Seg::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(0) }).collect();
        let block = Profile { outer: Ring2 { edges, area: 1.0 }, holes: Vec::new() };
        let side = n.cross(l.into[0]);
        let side = if side.mag() > 0.5 { side } else { n.cross(l.into[1]) };
        out = difference(&out, &crate::build::extrude(&block, &Frame::new(o, n, side)?, n, w, tol)?, tol)?;
    }
    Ok(out)
}

/// The source under every boolean's wrapper.
fn bare(s: &Source) -> &Source {
    match s {
        Source::Operand { of, .. } => bare(of),
        s => s,
    }
}

/// The body with one run worked, by the first length that leaves nothing of the tool but its blends; else the face beside a side that is left.
fn worked(b: &Brep, run: &[Leg], kind: Kind, tol: Tol) -> Piece {
    let far = match kind {
        Kind::Fillet { r } => r / libm::tan(libm::acos(run[0].into[0].dot(run[0].into[1]).clamp(-1.0, 1.0)) * 0.5),
        Kind::Chamfer { d1, d2 } => d1.max(d2),
    };
    let runs_on = run.iter().any(|l| l.ends.iter().any(|e| matches!(e, End::Into)));
    let mut last = Ok(Err(None));
    for i in 0..if runs_on { LENGTHS } else { 1 } {
        last = once(b, run, kind, REACH * far * (1u32 << i) as f64, tol);
        if let Ok(Ok(_)) = last {
            break;
        }
    }
    last
}

fn once(b: &Brep, run: &[Leg], kind: Kind, reach: f64, tol: Tol) -> Piece {
    let mut whole: Option<Brep> = None;
    for (k, l) in run.iter().enumerate() {
        let t = tool(b, l, kind, reach, k as u32, tol)?;
        whole = Some(match whole {
            None => t,
            Some(w) => union(&w, &t, tol)?,
        });
    }
    let whole = whole.ok_or(Refusal::BadRef { what: "fillet edge" })?;
    let mut out = if run[0].convex { difference(b, &whole, tol) } else { union(b, &whole, tol) }?;
    let op = if let Kind::Fillet { .. } = kind { OpKind::Fillet } else { OpKind::Chamfer };
    let keys: Vec<[Source; 2]> = run.iter().map(|l| {
        let mut k = l.faces.map(|f| b.faces[f as usize].src.clone());
        k.sort();
        k
    }).collect();
    let mut seen = vec![false; run.len()];
    for fi in 0..out.faces.len() {
        let Source::Operand { k: 1, of } = &out.faces[fi].src else { continue };
        let k = match bare(of) {
            Source::Swept { entity: EntityId(x), .. } if x % KINDS == BLEND => (x / KINDS) as usize,
            _ => return Ok(Err(keys.iter().find_map(|k| opened::beside(&out, fi as u32, k)).map(|k| opened::was(b, &out, k)))),
        };
        seen[k] = true;
        let from = u32::try_from(run[k].id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
        out.faces[fi].src = Source::Blend { op, edge: Box::new(EdgeRef { faces: keys[k].clone(), ends: None }) };
        out.faces[fi].name = Name { op, role: Role::Blend, a: from, b: 0 };
    }
    // A blend for every edge, and as many bodies as there were.
    if seen.contains(&false) || out.solids.len() != b.solids.len() {
        return Ok(Err(None));
    }
    crate::pattern::unwrap_first(&mut out);
    Ok(Ok(out))
}

/// What stops this road at an end of one of the edges `es`, where there is a thing to say of it.
fn why(b: &Brep, es: &[u32], tol: Tol) -> Option<&'static str> {
    for &e in es {
        let Some([p, w]) = sides(b, e, None, tol) else { continue };
        for (j, &v) in b.edges[e as usize].v.iter().enumerate() {
            let d = past(b, e, j)?;
            let round_edge = |e: u32| matches!(b.edges[e as usize].curve, Curve::Circle { .. });
            for &x in es.iter().filter(|&&x| x != e && b.edges[x as usize].v.contains(&v) && round_edge(x) != round_edge(e)) {
                let one_flat = sides(b, x, None, tol).is_some_and(|s| s.iter().any(|f| [p, w].contains(f) && kind_of(b, *f) == SurfaceKind::Plane));
                let on = past(b, x, if b.edges[x as usize].v[0] == v { 0 } else { 1 })?;
                if one_flat && !(on.dot(d) < 0.0 && on.cross(d).mag() <= tol.ang) {
                    return Some(ROUND_AND_STRAIGHT);
                }
            }
            // A blend that leaves one of the edge's own faces smoothly there.
            let at = b.vertices[v as usize].p;
            for x in round(b, v).into_iter().filter(|x| ![p, w].contains(x) && matches!(bare(&b.faces[*x as usize].src), Source::Blend { .. })) {
                let n = outward(&b.faces[x as usize], at).ok()?;
                if [p, w].iter().any(|&f| outward(&b.faces[f as usize], at).is_ok_and(|m| m.dot(n) > 0.0 && m.cross(n).mag() <= tol.ang)) {
                    return Some(THIRD_ROUNDING);
                }
            }
        }
    }
    None
}

/// What the edge road refused as `said`, by this one; `said` again where it is not this one's, or stops too.
pub(super) fn instead(b: &Brep, ids: &[Id], kind: Kind, said: Refusal, tol: Tol) -> Result<Brep, Refusal> {
    // DRAFT-RIM (SR1988): rounds down walls of two leans do not meet in the plane that halves their corner.
    if said == Refusal::Unsupported(LEANS) {
        return Err(said);
    }
    // A largest size that is none: into a rounding made before, half of it is refused as well.
    if let Refusal::RadiusTooLarge { max, .. } = said {
        let es: Vec<u32> = ids.iter().filter_map(|&id| if let Some(Entity::Edge(e)) = b.find(id) { Some(e) } else { None }).collect();
        if why(b, &es, tol) == Some(THIRD_ROUNDING) {
            let half = match kind {
                Kind::Fillet { .. } => super::fillet(b, ids, max * 0.5, tol),
                Kind::Chamfer { d1, d2 } => super::chamfer(b, ids, max * 0.5, max * 0.5 * d2 / d1, tol),
            };
            if half.is_err() {
                return Err(Refusal::Unsupported(THIRD_ROUNDING));
            }
        }
        return Err(said);
    }
    if !matches!(said, Refusal::Unsupported(_) | Refusal::NotClosedForm { .. } | Refusal::CornerNotBlended { .. } | Refusal::Contact { .. } | Refusal::RimBlocked { .. }) {
        return Err(said);
    }
    let es: Vec<u32> = ids.iter().filter_map(|&id| if let Some(Entity::Edge(e)) = b.find(id) { Some(e) } else { None }).collect();
    // The edges this road takes, by runs: all that touch one it does not take are left to the other.
    let (mut mine, mut rest): (Vec<Vec<u32>>, Vec<Id>) = (Vec::new(), Vec::new());
    let mut left = es.clone();
    while let Some(first) = left.pop() {
        let mut run = vec![first];
        while let Some(i) = left.iter().position(|x| run.iter().any(|y| b.edges[*x as usize].v.iter().any(|v| b.edges[*y as usize].v.contains(v)))) {
            run.push(left.swap_remove(i));
        }
        if runs(b, &run, tol).is_some_and(|r| r.iter().flatten().any(|l| asks(b, l, tol))) {
            mine.push(run);
        } else {
            rest.extend(run.iter().map(|&e| b.edges[e as usize].id));
        }
    }
    let said = why(b, &es, tol).filter(|_| !matches!(said, Refusal::RimBlocked { .. })).map_or(said, Refusal::Unsupported);
    if mine.is_empty() {
        return Err(said);
    }
    // Each edge by its ends, its middle and its faces' words: a boolean mints every Id anew.
    let mark = |b: &Brep, e: u32| {
        let ed = &b.edges[e as usize];
        let mut of: Vec<Source> = b.coedges.iter().filter(|c| c.edge == e).map(|c| b.faces[b.loops[c.loop_ as usize].face as usize].src.clone()).collect();
        of.sort();
        (ed.curve.point((ed.t0 + ed.t1) * 0.5), ed.v.map(|v| b.vertices[v as usize].p), of)
    };
    let marks: Vec<Vec<_>> = mine.iter().map(|r| r.iter().map(|&e| (mark(b, e), b.edges[e as usize].id)).collect()).collect();
    let mut w = if rest.is_empty() {
        b.clone()
    } else {
        match kind {
            Kind::Fillet { r } => super::fillet(b, &rest, r, tol),
            Kind::Chamfer { d1, d2 } => super::chamfer(b, &rest, d1, d2, tol),
        }?
    };
    for m in &marks {
        let same = |a: &(Vec3, [Vec3; 2], Vec<Source>), c: &(Vec3, [Vec3; 2], Vec<Source>)| {
            a.0.dist(c.0) <= tol.lin && a.2 == c.2 && (0..2).any(|i| a.1[0].dist(c.1[i]) <= tol.lin && a.1[1].dist(c.1[1 - i]) <= tol.lin)
        };
        let run: Option<Vec<u32>> = m.iter().map(|(k, _)| (0..w.edges.len() as u32).find(|&e| same(k, &mark(&w, e)))).collect();
        let Some(legs) = run.and_then(|r| runs(&w, &r, tol)).and_then(|mut r| if r.len() == 1 { r.pop() } else { None }) else { return Err(said) };
        w = match eased_by(m[0].1, kind, &|k| worked(&w, &legs, k, tol)) {
            Err(e @ (Refusal::RadiusTooLarge { .. } | Refusal::RimBlocked { .. })) => return Err(e),
            Err(_) => return Err(said),
            Ok(x) => x,
        };
    }
    Ok(w)
}
