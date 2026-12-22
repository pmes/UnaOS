//! The boolean's seam turn (SEAM-TURN, LEDGER SR1652): two whole bands of one cylinder that overlap along it, their seams on different
//! generators: a flange's bore over the pipe it is slid onto, its sketch's x not the pipe's.
//!
//! A band's seam is where its two rims start, no feature of the solid. Where each rim's other side is a flat face bounded there by the
//! rim alone, the seam can stand on any generator: the rims' starting angles, their two vertices, the seam line and the box move, and
//! no name, Id, surface or curve does. So before anything is intersected, such a band is turned to the other body's seam. A band whose
//! rim borders another round face (a bend, a rounded edge) keeps its seam, and the other body's is tried; when neither can turn, the
//! pair is refused as before. Bands that only touch along a circle are left alone.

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
        // The first overlapping band of the other body on this cylinder, and where its seam is.
        let to = other.faces.iter().enumerate().find_map(|(k, g)| {
            let (Surface::Cylinder { f: h, .. }, Some(w)) = (g.surface, g.uv) else { return None };
            if !whole(&w, tol) || crate::trim::is_cut(other, k as u32) || !matches!(intersect(&s.faces[fi].surface, &g.surface, tol), Ok(Intersection::Coincident)) {
                return None;
            }
            let z = |v: f64| (h.o + h.z * v - f.o).dot(f.z);
            let (a, b) = (z(w.v0), z(w.v1));
            (uv.v1.min(a.max(b)) - uv.v0.max(a.min(b)) > tol.lin).then(|| g.surface.point(w.u0, w.v0))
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

fn whole(uv: &UvBox, tol: Tol) -> bool {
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
