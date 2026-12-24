//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's SHELL (LEDGER SR1552): a wall thickness from a body.
//!
//! `shell(b, open, t, tol)` hollows a solid to a wall `t` thick and opens the planar face `open`. It is a TOPOLOGY-KEEPING
//! OFFSET, not a boolean (the boolean table refuses torus pairs, and a rounded box carries them): every face, edge and
//! vertex of the body is kept, and an inside copy of each is made in closed form:
//! - a plane moved `t` against its outward normal (its frame flipped so z stays outward, extrude's convention);
//! - a cylinder's radius `r - t` where the material is inside it (convex, a rounded edge), `r + t` where it is outside
//!   (concave, a hole or a pocket's corner); a torus's minor radius the same; the same frame, so the same (u, v);
//! - a vertex moved by THE vertex rule: `d` solves `n_i . d = -t_i` over the DISTINCT outward normals of the faces at it
//!   (a tangent junction, a side running into its rounded corner, shares one), the least-norm solution in their span,
//!   then checked on every face (`|n_i . d + t_i| <= Tol.lin`); `t_i` is `t`, and 0 on the open face, which is what runs
//!   the inside walls up to the open plane; an edge's interior point takes the same rule over its two faces;
//! - a line edge from its two inside vertices (its direction kept, else `ShellCollapse`); a circle edge in the same
//!   frame and parameter range, its centre moved along its axis and its radius from the inside point at its start.
//!
//! The inside faces run their loops the other way (material on their other side). The open face keeps its outer loop
//! and gains the inside copy of it as a hole: the rim. One shell, one solid; the genus is kept. The result is judged by
//! `validate` (a result that does not validate is refused with the validator's own refusal).
//!
//! NARROW FEATURES (a wall thinner than 2 t, where the two inside copies would cross) are refused `ShellNarrow`, by three
//! checks in order:
//! 1. EXACT, before anything is built: two parallel planes facing away from each other `w <= 2 t` apart whose regions
//!    overlap (a point inside both, by the exact planar point test `where2`, among each region's inner point, its loop
//!    vertices and its pieces' midpoints), and two coaxial cylinders, the outer convex and the inner concave, `w <= 2 t`
//!    apart whose axial and angular ranges overlap: the gap is the closed-form `w`.
//! 2. EXACT, while building: an inside edge whose length or radius is not positive (`ShellCollapse`, a rib's top).
//! 3. SAMPLED, after `validate`, for every other pair (a pocket's round wall near a flat outside): each inside face is
//!    sampled on a grid of spacing [`SHELL_SAMPLE`] x t (its plane's 2D grid inside its loops; a curved face's (u, v)
//!    grid by arc length) and each sample's distance taken to the triangles (the body's own `tessellate` at chord
//!    [`SHELL_CHORD`] x t) of every outside face that shares no vertex with its own face, the open face left out; a distance under
//!    `t - chord` refuses with the wall `distance + t`. WHAT IT CAN MISS, stated: a crossing whose region on the inside
//!    face holds no grid point (any region containing a square of side `SHELL_SAMPLE x t` holds one), and a wall
//!    between `2 t - chord` and `2 t` (a convex face's chords lie up to `chord` inside it, so the band is left to the
//!    exact checks rather than refused wrongly).
//!
//! Takes: plane, cylinder and torus faces with line and circle edges, the open face planar with one loop. Refuses by
//! name: `ShellBlend` (a convex blend with r <= t), `ShellNarrow`, `ShellCollapse`, `ShellFace` (a cone or a sphere),
//! `ShellOpen` ("not planar", "has a hole", "tangent to a neighbour", "not a face of the body"), `Unsupported` for an
//! ellipse or NURBS edge or a torus whose inside copy reaches its axis, `BadParam("shell t")`.
//!
//! Names: every outside face keeps its `src` (a word written before the shell names the same face after it); an inside
//! face's source is `Source::Inner { of }` (word `[inner <src>]`), its `Name` its original's.

use crate::Refusal;
use crate::build::Seg2;
use crate::classify::{FaceGeo, Where, face_geo, from2, inner_point, outward, plane_frame, seg2, where2};
use crate::curve::{Curve, Frame};
use crate::names::Source;
use crate::surface::{Surface, SurfaceKind};
use crate::topo::{Brep, Id, UvBox};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;
use geom_core::{Tol, Vec2, Vec3};

/// The sampled narrow check's grid spacing, as a share of the wall t.
pub const SHELL_SAMPLE: f64 = 0.5;
/// The sampled narrow check's tessellation chord, as a share of the wall t.
pub const SHELL_CHORD: f64 = 0.125;

/// CUT-CURVED (SR1559): the refusal of a shell of a body with a cut cylinder face (a keyway, a slot, a part-way flat).
pub const SHELL_CUT: &str = "shell of a body with a cut cylinder face: shell the body first, then cut the keyway or slot";

/// The solid `b` hollowed to a wall `t` thick, the planar face `open` opened (the module doc).
pub fn shell(b: &Brep, open: Id, t: f64, tol: Tol) -> Result<Brep, Refusal> {
    if !(t > tol.lin) || !t.is_finite() {
        return Err(Refusal::BadParam("shell t"));
    }
    let of = b.faces.iter().position(|f| f.id == open).ok_or(Refusal::ShellOpen { face: open, why: "not a face of the body" })? as u32;
    let fo = &b.faces[of as usize];
    if !matches!(fo.surface, Surface::Plane { .. }) {
        return Err(Refusal::ShellOpen { face: open, why: "not planar" });
    }
    if !fo.inner.is_empty() {
        return Err(Refusal::ShellOpen { face: open, why: "has a hole" });
    }
    if (0..b.faces.len() as u32).any(|fi| crate::trim::is_cut(b, fi)) {
        return Err(Refusal::Unsupported(SHELL_CUT));
    }
    for f in &b.faces {
        match f.surface {
            Surface::Cone { .. } => return Err(Refusal::ShellFace { face: f.id, kind: SurfaceKind::Cone }),
            Surface::Sphere { .. } => return Err(Refusal::ShellFace { face: f.id, kind: SurfaceKind::Sphere }),
            Surface::Cylinder { r, .. } if !f.reversed && r - t <= tol.lin => return Err(Refusal::ShellBlend { face: f.id, r, t }),
            Surface::Torus { minor, .. } if !f.reversed && minor - t <= tol.lin => return Err(Refusal::ShellBlend { face: f.id, r: minor, t }),
            Surface::Torus { major, minor, .. } if f.reversed && minor + t >= major - tol.lin => {
                return Err(Refusal::Unsupported("a torus whose inside copy reaches its axis"));
            }
            _ => {}
        }
    }
    if b.edges.iter().any(|e| matches!(e.curve, Curve::Ellipse { .. } | Curve::Nurbs(_) | Curve::Conic(_) | Curve::ConeCyl(_) | Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_))) {
        return Err(Refusal::Unsupported("shell of an ellipse or NURBS edge"));
    }
    exact_narrow(b, of, t, tol)?;

    // The faces at each vertex and along each edge (a seam edge has its one face twice: once is enough).
    let face_of_ce = |ce: u32| b.loops[b.coedges[ce as usize].loop_ as usize].face;
    let mut vfaces: Vec<Vec<u32>> = vec![Vec::new(); b.vertices.len()];
    let mut efaces: Vec<Vec<u32>> = vec![Vec::new(); b.edges.len()];
    for ce in 0..b.coedges.len() as u32 {
        let (f, e) = (face_of_ce(ce), b.coedges[ce as usize].edge);
        if !efaces[e as usize].contains(&f) {
            efaces[e as usize].push(f);
        }
        for v in b.edges[e as usize].v {
            if !vfaces[v as usize].contains(&f) {
                vfaces[v as usize].push(f);
            }
        }
    }
    let vin: Vec<Vec3> = b.vertices.iter().enumerate().map(|(i, v)| Ok(v.p + offset(b, v.p, &vfaces[i], of, t, tol)?)).collect::<Result<_, Refusal>>()?;
    let pair = |e: usize| -> (Id, Id) {
        let fs = &efaces[e];
        (b.faces[fs[0] as usize].id, b.faces[*fs.get(1).unwrap_or(&fs[0]) as usize].id)
    };
    let mut ein: Vec<(Curve, f64, f64)> = Vec::with_capacity(b.edges.len());
    for (i, e) in b.edges.iter().enumerate() {
        let (a, c) = pair(i);
        ein.push(match &e.curve {
            Curve::Line { dir, .. } => {
                let (p0, p1) = (vin[e.v[0] as usize], vin[e.v[1] as usize]);
                let len = (p1 - p0).dot(*dir);
                if !(len > tol.lin) {
                    return Err(Refusal::ShellCollapse { a, b: c, length: len, t });
                }
                (Curve::Line { o: p0, dir: *dir }, 0.0, len)
            }
            Curve::Circle { f, .. } => {
                let p = e.curve.point(e.t0);
                let q = p + offset(b, p, &efaces[i], of, t, tol)?;
                let (x, y, z) = f.local(q);
                let r = libm::hypot(x, y);
                let along = x * libm::cos(e.t0) + y * libm::sin(e.t0);
                if !(r > tol.lin) || !(along > 0.0) {
                    return Err(Refusal::ShellCollapse { a, b: c, length: if along > 0.0 { r } else { -r }, t });
                }
                (Curve::Circle { f: f.moved(f.o + f.z * z), r }, e.t0, e.t1)
            }
            _ => return Err(Refusal::Unsupported("shell of an ellipse or NURBS edge")),
        });
    }

    // The arena: the outside vertices, edges and faces at their own slots, the inside ones after them.
    let (nv, ne) = (b.vertices.len() as u32, b.edges.len() as u32);
    let mut nb = Brep::new();
    for v in &b.vertices {
        nb.add_vertex(v.name, v.p);
    }
    for (i, v) in b.vertices.iter().enumerate() {
        nb.add_vertex(v.name, vin[i]);
    }
    for e in &b.edges {
        nb.add_edge(e.name, e.curve.clone(), e.t0, e.t1, e.v[0], e.v[1]);
    }
    for (i, e) in b.edges.iter().enumerate() {
        let (c, t0, t1) = ein[i].clone();
        nb.add_edge(e.name, c, t0, t1, nv + e.v[0], nv + e.v[1]);
    }
    let coedges = |lp: u32| -> Vec<(u32, bool)> { b.loops[lp as usize].coedges.iter().map(|&ce| (b.coedges[ce as usize].edge, b.coedges[ce as usize].reversed)).collect() };
    // An inside loop: the same co-edges on the inside edges, in reverse order, each the other way.
    let inside = |l: &[(u32, bool)]| -> Vec<(u32, bool)> { l.iter().rev().map(|&(e, r)| (ne + e, !r)).collect() };
    let mut faces = Vec::new();
    for (fi, f) in b.faces.iter().enumerate() {
        let mut loops: Vec<Vec<(u32, bool)>> = b.face_loops(fi as u32).map(coedges).collect();
        if fi as u32 == of {
            let rim = inside(&loops[0]);
            loops.push(rim);
        }
        let k = nb.add_face(f.name, f.surface, f.reversed, f.uv, &loops);
        nb.faces[k as usize].src = f.src.clone();
        nb.faces[k as usize].also = f.also.clone();
        faces.push(k);
    }
    for (fi, f) in b.faces.iter().enumerate() {
        if fi as u32 == of {
            continue;
        }
        let loops: Vec<Vec<(u32, bool)>> = b.face_loops(fi as u32).map(|lp| inside(&coedges(lp))).collect();
        let (surface, reversed, uv) = match f.surface {
            Surface::Plane { .. } => {
                let pf = plane_frame(f).ok_or(Refusal::BadRef { what: "shell plane" })?;
                (Surface::Plane { f: Frame { o: pf.o - pf.z * t, x: pf.x, y: -pf.y, z: -pf.z } }, false, None)
            }
            Surface::Cylinder { f: cf, r } => {
                let r2 = if f.reversed { r + t } else { r - t };
                let uv = f.uv.map(|u| {
                    let (mut v0, mut v1) = (f64::INFINITY, f64::NEG_INFINITY);
                    for l in &loops {
                        for &(e, _) in l {
                            let (c, ta, tb) = &ein[(e - ne) as usize];
                            for s in [*ta, 0.5 * (ta + tb), *tb] {
                                let z = cf.local(c.point(s)).2;
                                v0 = v0.min(z);
                                v1 = v1.max(z);
                            }
                        }
                    }
                    UvBox { v0, v1, ..u }
                });
                (Surface::Cylinder { f: cf, r: r2 }, !f.reversed, uv)
            }
            Surface::Torus { f: tf, major, minor } => {
                let m2 = if f.reversed { minor + t } else { minor - t };
                (Surface::Torus { f: tf, major, minor: m2 }, !f.reversed, f.uv)
            }
            _ => return Err(Refusal::BadRef { what: "shell surface" }),
        };
        let k = nb.add_face(f.name, surface, reversed, uv, &loops);
        nb.faces[k as usize].src = Source::Inner { of: Box::new(f.src.clone()) };
        nb.faces[k as usize].also = f.also.iter().map(|s| Source::Inner { of: Box::new(s.clone()) }).collect();
        faces.push(k);
    }
    let sh = nb.add_shell(faces);
    nb.add_solid(vec![sh]);
    crate::validate::validate(&nb, tol)?;
    sampled_narrow(b, &nb, of, t, tol)?;
    Ok(nb)
}

/// THE vertex rule (module doc): the offset of a point on the faces `fs` (each face's distance `t`, the open face's 0).
fn offset(b: &Brep, p: Vec3, fs: &[u32], of: u32, t: f64, tol: Tol) -> Result<Vec3, Refusal> {
    let mut ns: Vec<(Vec3, f64)> = Vec::new();
    for &f in fs {
        let n = outward(&b.faces[f as usize], p)?;
        let ti = if f == of { 0.0 } else { t };
        match ns.iter().find(|(m, _)| m.cross(n).mag() <= tol.ang && m.dot(n) > 0.0) {
            Some(&(_, tj)) if libm::fabs(tj - ti) > tol.lin => {
                return Err(Refusal::ShellOpen { face: b.faces[of as usize].id, why: "tangent to a neighbour" });
            }
            Some(_) => {}
            None => ns.push((n, ti)),
        }
    }
    // A basis of the distinct normals (each kept when it leaves the span of those kept), then the Gram system.
    let mut basis: Vec<(Vec3, f64)> = Vec::new();
    let mut ortho: Vec<Vec3> = Vec::new();
    for &(n, ti) in &ns {
        let mut r = n;
        for o in &ortho {
            r = r - *o * r.dot(*o);
        }
        if r.mag() > tol.ang && basis.len() < 3 {
            ortho.push(r.normalize()?);
            basis.push((n, ti));
        }
    }
    let k = basis.len();
    let mut g = [[0.0f64; 4]; 3];
    for i in 0..k {
        for j in 0..k {
            g[i][j] = basis[i].0.dot(basis[j].0);
        }
        g[i][3] = -basis[i].1;
    }
    for c in 0..k {
        let piv = (c..k).max_by(|&x, &y| libm::fabs(g[x][c]).partial_cmp(&libm::fabs(g[y][c])).unwrap_or(core::cmp::Ordering::Equal)).unwrap_or(c);
        g.swap(c, piv);
        if libm::fabs(g[c][c]) <= tol.ang {
            return Err(Refusal::Undecidable);
        }
        for r in 0..k {
            if r != c {
                let m = g[r][c] / g[c][c];
                for q in c..4 {
                    g[r][q] -= m * g[c][q];
                }
            }
        }
    }
    let mut d = Vec3::ZERO;
    for i in 0..k {
        d += basis[i].0 * (g[i][3] / g[i][i]);
    }
    if ns.iter().any(|&(n, ti)| libm::fabs(n.dot(d) + ti) > tol.lin) {
        return Err(Refusal::Unsupported("faces at a vertex whose inside copies do not meet in one point"));
    }
    Ok(d)
}

/// The vertex slots of a face's loops.
fn verts(b: &Brep, f: u32) -> Vec<u32> {
    let mut v: Vec<u32> = Vec::new();
    for lp in b.face_loops(f) {
        for &ce in &b.loops[lp as usize].coedges {
            for x in b.edges[b.coedges[ce as usize].edge as usize].v {
                if !v.contains(&x) {
                    v.push(x);
                }
            }
        }
    }
    v
}

fn mid2(s: &Seg2) -> Vec2 {
    match s {
        Seg2::Line(a, b) => (*a + *b) * 0.5,
        Seg2::Oval(k) => k.at(k.start + k.sweep * 0.5),
        Seg2::Conic(k) => k.at(k.start + k.sweep * 0.5),
        Seg2::Ring(k) => k.at(k.start + k.sweep * 0.5),
        Seg2::Arc(k) => {
            let a = k.start + 0.5 * k.sweep;
            Vec2::new(k.centre.x + k.radius * libm::cos(a), k.centre.y + k.radius * libm::sin(a))
        }
    }
}

/// Whether the angle intervals [a0, a0 + la] and [b0, b0 + lb] (lengths in [0, 2 pi]) share more than `eps`.
fn arcs_meet(a0: f64, la: f64, b0: f64, lb: f64, eps: f64) -> bool {
    if la >= TAU - eps || lb >= TAU - eps {
        return la > eps && lb > eps;
    }
    let w = |x: f64| {
        let r = libm::fmod(x, TAU);
        if r < 0.0 { r + TAU } else { r }
    };
    let d = w(b0 - a0);
    d < la - eps || w(a0 - b0) < lb - eps
}

/// Checks 1 of the module doc: parallel planes and coaxial cylinders, the gap in closed form.
fn exact_narrow(b: &Brep, of: u32, t: f64, tol: Tol) -> Result<(), Refusal> {
    let n = b.faces.len() as u32;
    for i in 0..n {
        for j in 0..n {
            if i == j || i == of || j == of {
                continue;
            }
            let (fa, fb) = (&b.faces[i as usize], &b.faces[j as usize]);
            match (fa.surface, fb.surface) {
                (Surface::Plane { .. }, Surface::Plane { .. }) if i < j => {
                    let (Some(pa), Some(pb)) = (plane_frame(fa), plane_frame(fb)) else { continue };
                    if !(pa.z.dot(pb.z) < 0.0 && pa.z.cross(pb.z).mag() <= tol.ang) {
                        continue;
                    }
                    let w = (pa.o - pb.o).dot(pa.z);
                    if !(w > tol.lin && w <= 2.0 * t + tol.lin) {
                        continue;
                    }
                    let FaceGeo::Planar { segs: sa, .. } = face_geo(b, i)? else { continue };
                    let mut sb = Vec::new();
                    for lp in b.face_loops(j) {
                        for &ce in &b.loops[lp as usize].coedges {
                            let (ta, tb) = b.coedge_range(ce);
                            sb.push(seg2(&pa, &b.edges[b.coedges[ce as usize].edge as usize].curve, ta, tb)?);
                        }
                    }
                    let mut cands: Vec<Vec2> = Vec::new();
                    for s in [&sa, &sb] {
                        if let Ok(q) = inner_point(s, tol) {
                            cands.push(q);
                        }
                        for x in s.iter() {
                            cands.push(x.start());
                            cands.push(mid2(x));
                        }
                    }
                    for q in cands {
                        if matches!(where2(&sa, q, tol), Ok(Where::Inside)) && matches!(where2(&sb, q, tol), Ok(Where::Inside)) {
                            return Err(Refusal::ShellNarrow { a: fa.id, b: fb.id, wall: w, t, at: from2(&pa, q) });
                        }
                    }
                }
                (Surface::Cylinder { f: ca, r: ra }, Surface::Cylinder { f: cb, r: rb }) if !fa.reversed && fb.reversed => {
                    let off = cb.o - ca.o;
                    if ca.z.cross(cb.z).mag() > tol.ang || (off - ca.z * off.dot(ca.z)).mag() > tol.lin || !(ra > rb) {
                        continue;
                    }
                    let w = ra - rb;
                    if w > 2.0 * t + tol.lin {
                        continue;
                    }
                    let (Some(ua), Some(ub)) = (fa.uv, fb.uv) else { continue };
                    let s = if cb.z.dot(ca.z) > 0.0 { 1.0 } else { -1.0 };
                    let h = off.dot(ca.z);
                    let (y0, y1) = (h + s * ub.v0, h + s * ub.v1);
                    let (lo, hi) = (ua.v0.max(y0.min(y1)), ua.v1.min(y0.max(y1)));
                    if !(hi - lo > tol.lin) {
                        continue;
                    }
                    let ang = |u: f64| {
                        let d = cb.x * libm::cos(u) + cb.y * libm::sin(u);
                        libm::atan2(d.dot(ca.y), d.dot(ca.x))
                    };
                    let lb = ub.u1 - ub.u0;
                    let b0 = if s > 0.0 { ang(ub.u0) } else { ang(ub.u1) };
                    if !arcs_meet(ua.u0, ua.u1 - ua.u0, b0, lb, tol.ang) {
                        continue;
                    }
                    let at = ca.o + ca.z * (0.5 * (lo + hi)) + (ca.x * libm::cos(ua.u0) + ca.y * libm::sin(ua.u0)) * ra;
                    return Err(Refusal::ShellNarrow { a: fa.id, b: fb.id, wall: w, t, at });
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// The sample points of inside face `fi` of `nb` (the module doc's check 3): a planar face's grid inside its loops, a
/// curved face's (u, v) grid, each spacing at most `s` mm.
fn samples(nb: &Brep, fi: u32, s: f64, tol: Tol) -> Result<Vec<Vec3>, Refusal> {
    let mut out = Vec::new();
    match face_geo(nb, fi)? {
        FaceGeo::Planar { f, segs } => {
            let (mut lo, mut hi) = (Vec2::new(f64::INFINITY, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
            for x in &segs {
                for q in [x.start(), mid2(x), x.end()] {
                    lo = Vec2::new(lo.x.min(q.x), lo.y.min(q.y));
                    hi = Vec2::new(hi.x.max(q.x), hi.y.max(q.y));
                }
                if let Seg2::Arc(k) = x {
                    lo = Vec2::new(lo.x.min(k.centre.x - k.radius), lo.y.min(k.centre.y - k.radius));
                    hi = Vec2::new(hi.x.max(k.centre.x + k.radius), hi.y.max(k.centre.y + k.radius));
                }
            }
            let (nx, ny) = (libm::ceil((hi.x - lo.x) / s) as usize, libm::ceil((hi.y - lo.y) / s) as usize);
            for i in 0..=nx {
                for j in 0..=ny {
                    let q = Vec2::new(lo.x + (hi.x - lo.x) * i as f64 / nx.max(1) as f64, lo.y + (hi.y - lo.y) * j as f64 / ny.max(1) as f64);
                    if matches!(where2(&segs, q, tol), Ok(Where::Inside)) {
                        out.push(from2(&f, q));
                    }
                }
            }
        }
        FaceGeo::Box { surface, uv } => {
            let (ru, rv) = match surface {
                Surface::Cylinder { r, .. } => (r, 1.0),
                Surface::Torus { major, minor, .. } => (major + minor, minor),
                _ => return Ok(out),
            };
            let nu = libm::ceil(ru * (uv.u1 - uv.u0) / s).max(1.0) as usize;
            let nv = libm::ceil(rv * (uv.v1 - uv.v0) / s).max(1.0) as usize;
            for i in 0..=nu {
                for j in 0..=nv {
                    out.push(surface.point(uv.u0 + (uv.u1 - uv.u0) * i as f64 / nu as f64, uv.v0 + (uv.v1 - uv.v0) * j as f64 / nv as f64));
                }
            }
        }
        FaceGeo::Other | FaceGeo::Trimmed { .. } => {}
    }
    Ok(out)
}

/// Check 3 of the module doc on the built shell `nb` of `b` (outside face k of `nb` is face k of `b`; inside face
/// `b.faces.len() + m` is the copy of the m-th face that is not the open one).
fn sampled_narrow(b: &Brep, nb: &Brep, of: u32, t: f64, tol: Tol) -> Result<(), Refusal> {
    let chord = SHELL_CHORD * t;
    // The outside faces are the body's own: its tessellation (the shell's inside faces may cross where it is narrow).
    let tess = crate::tess::tessellate(b, chord, tol)?;
    let nf = b.faces.len();
    // The triangles of each outside face, and their box.
    let mut tris: Vec<Vec<[Vec3; 3]>> = vec![Vec::new(); nf];
    for (k, tri) in tess.mesh.triangles.iter().enumerate() {
        let Some(fi) = b.faces.iter().position(|f| f.id == tess.face_of[k]) else { continue };
        if fi < nf {
            tris[fi].push(tri.map(|i| tess.mesh.positions[i as usize]));
        }
    }
    let boxes: Vec<(Vec3, Vec3)> = tris
        .iter()
        .map(|ts| {
            let mut lo = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut hi = -lo;
            for p in ts.iter().flatten() {
                lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
                hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
            }
            (lo, hi)
        })
        .collect();
    let vs: Vec<Vec<u32>> = (0..nf as u32).map(|f| verts(b, f)).collect();
    let originals: Vec<u32> = (0..nf as u32).filter(|&f| f != of).collect();
    for (m, &f) in originals.iter().enumerate() {
        let cands: Vec<usize> = (0..nf).filter(|&g| g as u32 != f && g as u32 != of && !vs[g].iter().any(|v| vs[f as usize].contains(v))).collect();
        for p in samples(nb, (nf + m) as u32, SHELL_SAMPLE * t, tol)? {
            for &g in &cands {
                let (lo, hi) = boxes[g];
                let q = Vec3::new(p.x.max(lo.x).min(hi.x), p.y.max(lo.y).min(hi.y), p.z.max(lo.z).min(hi.z));
                if (p - q).mag() >= t {
                    continue;
                }
                for tri in &tris[g] {
                    let Ok((c, _)) = geom_core::closest_point_triangle(p, tri[0], tri[1], tri[2], tol) else { continue };
                    let d = (p - c).mag();
                    if d < t - chord - tol.lin {
                        return Err(Refusal::ShellNarrow { a: b.faces[f as usize].id, b: b.faces[g].id, wall: d + t, t, at: p });
                    }
                }
            }
        }
    }
    Ok(())
}

/// A shell refusal as the sentence a person acts on, each face spelled by `word` (the caller's durable word for a face
/// of the body it shelled); None for a refusal that is not the shell's own.
pub fn shell_words(r: &Refusal, word: &dyn Fn(Id) -> String) -> Option<String> {
    let mm = |x: f64| alloc::format!("{:.3}", x);
    Some(match *r {
        Refusal::ShellBlend { face, r, t } => alloc::format!(
            "the rounded face [{}] has radius {} mm; a {} mm wall leaves nothing inside it: use a wall under {} mm",
            word(face), mm(r), mm(t), mm(r)
        ),
        Refusal::ShellNarrow { a, b, wall, t, at } => alloc::format!(
            "the wall between [{}] and [{}] is {} mm thick at ({}, {}, {}); a {} mm shell needs more than {} mm there: use a wall under {} mm or thicken it",
            word(a), word(b), mm(wall), mm(at.x), mm(at.y), mm(at.z), mm(t), mm(2.0 * t), mm(0.5 * wall)
        ),
        Refusal::ShellCollapse { a, b, length, t } => alloc::format!(
            "where [{}] meets [{}] the inside would be {} mm long: the feature there is narrower than twice the {} mm wall; use a thinner wall",
            word(a), word(b), mm(length), mm(t)
        ),
        Refusal::ShellFace { face, kind } => alloc::format!(
            "the face [{}] is a {}: a shell is made of planes, cylinders and tori only",
            word(face),
            match kind {
                SurfaceKind::Cone => "cone",
                SurfaceKind::Sphere => "sphere",
                _ => "surface the shell does not offset",
            }
        ),
        Refusal::ShellOpen { face, why } => alloc::format!(
            "the face [{}] cannot be the open face: {}{}",
            word(face),
            match why {
                "not planar" => "it is not flat; open a flat face",
                "has a hole" => "it has a hole or a feature in it; open a face with one outline",
                "tangent to a neighbour" => "a rounded face runs into it smoothly, so its edge has no wall to cut",
                _ => why,
            },
            ""
        ),
        _ => return None,
    })
}
