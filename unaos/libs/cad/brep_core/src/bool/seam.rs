//! The boolean's seam turn (SEAM-TURN, LEDGER SR1652): two whole bands of one cylinder that overlap along it or meet end to end, their
//! seams on different generators: a flange's bore over the pipe it is slid onto, its sketch's x not the pipe's.
//!
//! A band's seam is where its two rims start, no feature of the solid. Where each rim's other side is a flat face bounded there by the
//! rim alone, the seam can stand on any generator: the rims' starting angles, their two vertices, the seam line and the box move, and
//! no name, Id, surface or curve does. So before anything is intersected, such a band is turned to the other body's seam. A band whose
//! rim borders another round face (a bend, a rounded edge) keeps its seam, and the other body's is tried; when neither can turn, the
//! pair is refused as before. TOUCHING-BANDS (LEDGER SR1669): a band that only touches the other's, end to end, is turned too, or the two
//! would join as two faces with a ring between them that bounds nothing.

use super::*;

/// `s` with each band that needs it turned to `other`'s seam; None when none does.
pub(super) fn turned(s: &Brep, other: &Brep, tol: Tol) -> Option<Brep> {
    let mut out: Option<Brep> = None;
    for fi in 0..s.faces.len() {
        let Some((rims, line)) = loose(s, fi as u32, tol) else { continue };
        let (Surface::Cylinder { f, r }, Some(uv)) = (s.faces[fi].surface, s.faces[fi].uv) else { continue };
        let ang = |f: &Frame, p: Vec3| {
            let (x, y, _) = f.local(p);
            libm::atan2(y, x)
        };
        // The first band of the other body on this cylinder that this one overlaps by more than `by`, and where its seam is: one that
        // overlaps before one that only touches (SR1669), or the overlapping pair would be refused.
        let nearest = |by: f64| other.faces.iter().enumerate().find_map(|(k, g)| {
            let (Surface::Cylinder { f: h, .. }, Some(w)) = (g.surface, g.uv) else { return None };
            if !whole(&w, tol) || crate::trim::is_cut(other, k as u32) || !matches!(intersect(&s.faces[fi].surface, &g.surface, tol), Ok(Intersection::Coincident)) {
                return None;
            }
            let z = |v: f64| (h.o + h.z * v - f.o).dot(f.z);
            let (a, b) = (z(w.v0), z(w.v1));
            (uv.v1.min(a.max(b)) - uv.v0.max(a.min(b)) >= by).then(|| g.surface.point(w.u0, w.v0))
        });
        // SR1726: between the two, a cut wall it lies over has the say, if only that the seam stays.
        let to = nearest(tol.lin).or_else(|| match off_mouths(&s.faces[fi], &uv, other, tol) {
            Some(p) => p,
            None => nearest(-tol.lin).or_else(|| touched(&s.faces[fi], &uv, other, tol)).or_else(|| on_bend(s, &rims, &s.faces[fi].surface, other, tol)),
        });
        let Some(p) = to else { continue };
        let d = wrap(ang(&f, p) - uv.u0);
        if d.min(TAU - d) <= tol.lin / r {
            continue;
        }
        let w = out.get_or_insert_with(|| s.clone());
        let u0 = ang(&f, p);
        w.faces[fi].uv = Some(UvBox { u0, u1: u0 + (uv.u1 - uv.u0), ..uv });
        for e in rims {
            let e = &mut w.edges[e as usize];
            let Curve::Circle { f: c, .. } = &e.curve else { continue };
            let (t0, turn) = (ang(c, p), e.t1 - e.t0);
            (e.t0, e.t1) = (t0, t0 + turn);
            let at = e.curve.point(t0);
            w.vertices[e.v[0] as usize].p = at;
        }
        let e = &mut w.edges[line as usize];
        if let Curve::Line { o, dir } = &mut e.curve {
            *o = w.vertices[e.v[0] as usize].p - *dir * e.t0;
        }
    }
    out
}

/// COLLAR-OVER-CUT (LEDGER SR1726): where band `f` lies over a cut wall of `other` and its seam runs through a hole's mouth or a keyway
/// there, which would part the band's own patch of wall in the mouth in two: the first place, of twelve round the turn, where the wall is
/// whole along the band. `Some(None)`: over a cut wall, and the seam stays, clear as it stands or with no such place (the wall ends under
/// the band all round, a mitre). None: over no cut wall.
fn off_mouths(f: &Face, uv: &UvBox, other: &Brep, tol: Tol) -> Option<Option<Vec3>> {
    other.faces.iter().enumerate().find_map(|(k, g)| {
        let (Surface::Cylinder { f: h, .. }, Some(w)) = (g.surface, g.uv) else { return None };
        if !crate::trim::is_cut(other, k as u32) || !matches!(intersect(&f.surface, &g.surface, tol), Ok(Intersection::Coincident)) {
            return None;
        }
        let z = |v: f64| (f.surface.point(uv.u0, v) - h.o).dot(h.z);
        let (lo, hi) = (w.v0.max(z(uv.v0).min(z(uv.v1))), w.v1.min(z(uv.v0).max(z(uv.v1))));
        let (x, y, _) = h.local(f.surface.point(uv.u0, uv.v0));
        let own = libm::atan2(y, x);
        let clear = |i: usize| crate::trim::whole_along(other, k as u32, own + TAU * i as f64 / 12.0, lo, hi, tol);
        if hi - lo <= tol.lin {
            return None;
        }
        Some((0..12).find(|&i| clear(i)).filter(|&i| i > 0).map(|i| g.surface.point(own + TAU * i as f64 / 12.0, lo)))
    })
}

/// FLANGE-ON-BEND (LEDGER SR1753): the corner of the rim a bend of `other` ends in, where band `band` starts from that very rim (a flange's bore on
/// a pipe's bend): the bend's own seam cannot turn, so the band's stands there.
fn on_bend(s: &Brep, rims: &[u32; 2], band: &Surface, other: &Brep, tol: Tol) -> Option<Vec3> {
    let mine: Vec<(Frame, f64)> = rims.iter().filter_map(|&e| if let Curve::Circle { f, r } = s.edges[e as usize].curve { Some((f, r)) } else { None }).collect();
    (0..other.faces.len()).filter(|&k| near::along_bend(&other.faces[k].surface, band, tol)).find_map(|k| {
        other.face_loops(k as u32).flat_map(|l| &other.loops[l as usize].coedges).find_map(|&c| {
            let e = &other.edges[other.coedges[c as usize].edge as usize];
            let Curve::Circle { f, r } = e.curve else { return None };
            let same = e.v[0] == e.v[1] && mine.iter().any(|(g, q)| g.o.dist(f.o) <= tol.lin && g.z.cross(f.z).mag() <= tol.ang && libm::fabs(q - r) <= tol.lin);
            same.then(|| other.vertices[e.v[0] as usize].p)
        })
    })
}

/// FLAT-INTO-ROUND (LEDGER SR1751): a point of the first straight edge of `other` that lies along band `f` where a flat of `other` touches it
/// and ends (a bar's side at the disc on its end). The band parts there whatever its seam does, so the seam stands there too, and
/// what is left of the band is one face.
fn touched(f: &Face, uv: &UvBox, other: &Brep, tol: Tol) -> Option<Vec3> {
    let Surface::Cylinder { f: g, r } = f.surface else { return None };
    (0..other.faces.len()).filter(|&p| other.faces[p].surface.kind() == SurfaceKind::Plane).find_map(|p| {
        let h = other.faces[p].surface.frame();
        if libm::fabs(h.z.dot(g.z)) > tol.ang || libm::fabs(libm::fabs((h.o - g.o).dot(h.z)) - r) > tol.lin {
            return None;
        }
        other.face_loops(p as u32).flat_map(|l| &other.loops[l as usize].coedges).find_map(|&c| {
            let e = &other.edges[other.coedges[c as usize].edge as usize];
            let ends = e.v.map(|v| other.vertices[v as usize].p);
            let v = ends.map(|q| g.local(q).2);
            let on = matches!(e.curve, Curve::Line { .. }) && ends.iter().all(|q| f.surface.distance(*q) <= tol.lin);
            (on && uv.v1.min(v[0].max(v[1])) - uv.v0.max(v[0].min(v[1])) > tol.lin).then_some(ends[0])
        })
    })
}

/// CUT-BAND-FLANGE (LEDGER SR1655): `s` with each cut wall ringed where a whole band of `other` ends on it, and those rings (a flange
/// slid onto a mitred leg: its bore is a whole band, the leg's wall runs on to the mitre). Between a whole rim of the wall and the
/// first thing that cuts it the wall is whole round, so a circle there parts it into a band, its uv box, and the rest; the pair is then
/// two whole bands on one stretch and faces that only touch. A ring is no feature: it carries the name of the other body's rim, which
/// lies on it, and step 6c takes it out again. None when nothing is ringed: a band that reaches past the whole stretch, or a wall with
/// no whole rim, stays refused as before.
pub(super) fn ringed(s: &Brep, other: &Brep, tol: Tol) -> Option<(Brep, Vec<u32>)> {
    let mut out: Option<(Brep, Vec<u32>)> = None;
    for fi in 0..s.faces.len() as u32 {
        let (Surface::Cylinder { f, .. }, Some(uv)) = (s.faces[fi as usize].surface, s.faces[fi as usize].uv) else { continue };
        if !crate::trim::is_cut(s, fi) {
            continue;
        }
        // The rims of the other body's whole bands lying on this wall: how far along it each is, and its edge.
        let mut at: Vec<(f64, u32)> = Vec::new();
        for (k, g) in other.faces.iter().enumerate() {
            let (Surface::Cylinder { .. }, Some(w)) = (g.surface, g.uv) else { continue };
            if !whole(&w, tol) || crate::trim::is_cut(other, k as u32) || !matches!(intersect(&s.faces[fi as usize].surface, &g.surface, tol), Ok(Intersection::Coincident)) {
                continue;
            }
            let ends = [w.v0, w.v1].map(|v| (g.surface.point(w.u0, v) - f.o).dot(f.z));
            if uv.v1.min(ends[0].max(ends[1])) - uv.v0.max(ends[0].min(ends[1])) <= tol.lin {
                continue;
            }
            for &c in &other.loops[g.outer as usize].coedges {
                let e = other.coedges[c as usize].edge;
                if let Curve::Circle { f: h, .. } = &other.edges[e as usize].curve {
                    at.push(((h.o - f.o).dot(f.z), e));
                }
            }
        }
        if at.is_empty() {
            continue;
        }
        for (i, stretch) in stretches(s, fi, tol) {
            // From the rim outwards, each ring parts the band behind it from the wall ahead.
            let (from, to) = stretch;
            let up = (to - from).signum();
            let mut here: Vec<(f64, u32)> = at.iter().copied().filter(|x| (x.0 - from) * up > tol.lin && (to - x.0) * up > tol.lin).collect();
            here.sort_by(|x, y| ((x.0 - y.0) * up).partial_cmp(&0.0).unwrap_or(Ordering::Equal));
            here.dedup_by(|x, y| libm::fabs(x.0 - y.0) <= tol.lin);
            for (v, e) in here {
                let (w, rings) = out.get_or_insert_with(|| (s.clone(), Vec::new()));
                rings.push(ring(w, fi, i, v, &other.edges[e as usize], other.vertices[other.edges[e as usize].v[0] as usize].name));
            }
        }
    }
    out
}

/// Each whole rim of cut wall `fi` (its co-edge's place in the outer loop) with the stretch the wall runs from it uncut: from the rim to
/// the nearest point of anything else that bounds the wall.
fn stretches(s: &Brep, fi: u32, tol: Tol) -> Vec<(usize, (f64, f64))> {
    let face = &s.faces[fi as usize];
    let (Surface::Cylinder { f, .. }, Ok(rows)) = (face.surface, crate::trim::unrolled(s, fi)) else { return Vec::new() };
    let es: Vec<u32> = s.loops[face.outer as usize].coedges.iter().map(|&c| s.coedges[c as usize].edge).collect();
    let n = es.len();
    let mut out = Vec::new();
    for i in 0..n {
        let e = &s.edges[es[i] as usize];
        let seam = es[(i + 1) % n];
        let rim = e.v[0] == e.v[1] && matches!(e.curve, Curve::Circle { .. });
        if !rim || seam != es[(i + n - 1) % n] || !matches!(s.edges[seam as usize].curve, Curve::Line { .. }) {
            continue;
        }
        let rest: Vec<Vec<crate::trim::Piece>> =
            rows.iter().enumerate().map(|(l, r)| r.iter().enumerate().filter(|(j, _)| l > 0 || (es[*j] != seam && es[*j] != es[i])).map(|x| *x.1).collect()).collect();
        let bx = crate::trim::bounds(&rest, &f);
        let v = rows[0][i].va;
        if bx.v0 > v + tol.lin {
            out.push((i, (v, bx.v0)));
        } else if bx.v1 < v - tol.lin {
            out.push((i, (v, bx.v1)));
        }
    }
    out
}

/// Rings wall `fi` of `s` at `v`, between the whole rim at place `i` of its outer loop and the rest of it; returns the ring's edge.
fn ring(s: &mut Brep, fi: u32, i: usize, v: f64, like: &crate::topo::Edge, corner: Name) -> u32 {
    let face = s.faces[fi as usize].clone();
    let ces = s.loops[face.outer as usize].coedges.clone();
    let n = ces.len();
    let (back, rim, on) = (s.coedges[ces[(i + n - 1) % n] as usize], s.coedges[ces[i] as usize], s.coedges[ces[(i + 1) % n] as usize]);
    let (re, seam) = (s.edges[rim.edge as usize].clone(), s.edges[on.edge as usize].clone());
    let (Curve::Circle { f: c, r }, Curve::Line { o, dir }, Surface::Cylinder { f, .. }, Some(uv)) = (&re.curve, &seam.curve, face.surface, face.uv) else { return rim.edge };
    let from = (c.o - f.o).dot(f.z);
    let t = (v - (*o - f.o).dot(f.z)) / dir.dot(f.z);
    let p = s.add_vertex(corner, seam.curve.point(t));
    let e = s.add_edge(like.name, Curve::Circle { f: Frame { o: c.o + f.z * (v - from), ..*c }, r: *r }, re.t0, re.t1, p, p);
    // The seam's stretch by the rim is the band's, the rest stays the wall's.
    let near = if seam.v[0] == re.v[0] {
        (s.edges[on.edge as usize].t0, s.edges[on.edge as usize].v[0]) = (t, p);
        s.add_edge(seam.name, seam.curve.clone(), seam.t0, t, seam.v[0], p)
    } else {
        (s.edges[on.edge as usize].t1, s.edges[on.edge as usize].v[1]) = (t, p);
        s.add_edge(seam.name, seam.curve.clone(), t, seam.t1, p, seam.v[1])
    };
    s.coedges[ces[i] as usize].edge = e;
    let (lo, hi) = (from.min(v), from.max(v));
    let band = s.add_face(face.name, face.surface, face.reversed, Some(UvBox { v0: lo, v1: hi, ..uv }), &[vec![(rim.edge, rim.reversed), (near, on.reversed), (e, !rim.reversed), (near, back.reversed)]]);
    let b = &mut s.faces[band as usize];
    (b.id, b.src, b.also) = (face.id, face.src, face.also);
    s.faces[fi as usize].uv = Some(if v > from { UvBox { v0: v, ..uv } } else { UvBox { v1: v, ..uv } });
    for sh in &mut s.shells {
        if sh.faces.contains(&fi) {
            sh.faces.push(band);
        }
    }
    e
}

pub(super) fn whole(uv: &UvBox, tol: Tol) -> bool {
    libm::fabs(uv.u1 - uv.u0 - TAU) <= tol.ang
}

/// A whole band whose seam is free to move (module doc): its two rims and its seam line.
fn loose(s: &Brep, fi: u32, tol: Tol) -> Option<([u32; 2], u32)> {
    let f = &s.faces[fi as usize];
    if f.surface.kind() != SurfaceKind::Cylinder || !f.inner.is_empty() || !f.uv.is_some_and(|uv| whole(&uv, tol)) {
        return None;
    }
    let es: Vec<u32> = s.loops[f.outer as usize].coedges.iter().map(|&c| s.coedges[c as usize].edge).collect();
    let rims: Vec<u32> = es.iter().copied().filter(|&e| matches!(s.edges[e as usize].curve, Curve::Circle { .. }) && s.edges[e as usize].v[0] == s.edges[e as usize].v[1]).collect();
    let line: Vec<u32> = es.iter().copied().filter(|&e| matches!(s.edges[e as usize].curve, Curve::Line { .. })).collect();
    let ([a, b], [l, m]) = (&rims[..], &line[..]) else { return None };
    // Beyond each rim a flat face, the rim its whole loop there.
    let flat = |e: u32| {
        s.loops.iter().any(|l| l.face != fi && l.coedges.len() == 1 && s.coedges[l.coedges[0] as usize].edge == e && s.faces[l.face as usize].surface.kind() == SurfaceKind::Plane)
    };
    (es.len() == 4 && a != b && l == m && flat(*a) && flat(*b)).then_some(([*a, *b], *l))
}
