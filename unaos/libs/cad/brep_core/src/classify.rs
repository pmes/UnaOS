//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core point classification (VUGBREP2, LEDGER SR481): where a point
//! lies against a face (inside, outside, on its boundary) and against a solid (by ray parity), the one judge the
//! booleans (src/bool.rs) read.
//!
//! - A planar face is read in its own frame (o, x, y·s, z·s), s = −1 when the face is reversed, so its outer loop is
//!   counter-clockwise (tess.rs's frame). Its loops become build.rs's `Seg2` pieces. In-face is 2D crossing parity:
//!   every straight edge is decided by `orient2d` (an `Uncertain` makes the ray ambiguous, never a sign), arcs in
//!   closed form with Tol bands. A ray within Tol of a vertex, tangent to an arc or along a line is ambiguous and the
//!   next fixed direction is tried; when every direction is ambiguous the answer is `Undecidable`.
//! - A curved face is its uv box; only the cylinder's (u, v) is inverted here (cone / sphere / torus: VUG-BREP-SSI).
//! - In-solid: `On` when the point lies on a face, else ray parity over the faces: a plane by its parameter, a
//!   cylinder by geom_core's `line_cylinder` (VUGQUADRIC SR1325; also the booleans' edge/cylinder pierce), each
//!   hit then in-face.
//!   VUGBREPSWAP (SR492, VUG-BREP-SEAM): the ray / plane parameter is geom_core's `line_plane` and the point's side of
//!   the plane is geom_core's exact `orient3d`; an `Uncertain` side, or one that disagrees with the parameter's sign,
//!   makes the direction ambiguous. In-face, the ray / line and ray / arc solves are geom_core's `line_line2` and
//!   `line_circle2`.

use crate::Refusal;
use crate::build::{Oval2, Seg2};
use crate::curve::{Curve, Frame};
use geom_core::{
    Arc2, Circle2, Cylinder, Line, Line2, LineCircle, LineCylinder, LineLine2, LinePlane, LineRevolution, Plane, Predicate, Tol, Vec2,
    Vec3, line_circle2, line_cylinder, line_line2, line_plane, line_revolution, orient2d, orient3d,
};
use crate::surface::Surface;
use crate::topo::{Brep, Face, UvBox};
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, TAU};

/// A sub-face against the other solid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    In,
    Out,
    /// On a face of the other solid whose outward normal points the same way.
    OnSame,
    /// On a face of the other solid whose outward normal points the other way.
    OnOpposite,
}

/// A point against a face or a solid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Inside,
    Outside,
    Boundary,
}

/// A face's geometry for classification.
#[derive(Clone, Debug)]
pub(crate) enum FaceGeo {
    /// The face frame (z the outward normal) and its loops' pieces in that frame.
    Planar { f: Frame, segs: Vec<Seg2> },
    /// A curved uv-rectangle face.
    Box { surface: Surface, uv: UvBox },
    /// A curved face with no uv box (not built by this crate).
    Other,
    /// CUT-CURVED (SR1559): a cut cylinder face (or cone face, SR1627), its loops unrolled (`trim::unrolled`) and its region's cells.
    /// `rd` the surface as the walk reads it.
    Trimmed { surface: Surface, pieces: Vec<Vec<crate::trim::Piece>>, cells: Vec<UvBox>, rd: crate::trim::Round },
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

/// The face frame of a planar face: outward z, the outer loop counter-clockwise about it.
pub(crate) fn plane_frame(face: &Face) -> Option<Frame> {
    let Surface::Plane { f } = face.surface else { return None };
    let s = if face.reversed { -1.0 } else { 1.0 };
    Some(Frame { o: f.o, x: f.x, y: f.y * s, z: f.z * s })
}

pub(crate) fn to2(f: &Frame, p: Vec3) -> Vec2 {
    let d = p - f.o;
    Vec2::new(d.dot(f.x), d.dot(f.y))
}

pub(crate) fn from2(f: &Frame, q: Vec2) -> Vec3 {
    f.o + f.x * q.x + f.y * q.y
}

/// The span (ta -> tb) of a curve lying in the plane of `f`, as a 2D piece in traversal order.
pub(crate) fn seg2(f: &Frame, c: &Curve, ta: f64, tb: f64) -> Result<Seg2, Refusal> {
    match c {
        Curve::Line { .. } => Ok(Seg2::Line(to2(f, c.point(ta)), to2(f, c.point(tb)))),
        Curve::Circle { f: cf, r } => {
            let s = if cf.z.dot(f.z) > 0.0 { 1.0 } else { -1.0 };
            let centre = to2(f, cf.o);
            let d = to2(f, c.point(ta)) - centre;
            Ok(Seg2::Arc(Arc2 { centre, radius: *r, start: libm::atan2(d.y, d.x), sweep: (tb - ta) * s }))
        }
        // CUT-SLOPE (SR1626)
        Curve::Ellipse { f: cf, a, b } => {
            let v = |d: Vec3| Vec2::new(d.dot(f.x), d.dot(f.y));
            Ok(Seg2::Oval(Oval2 { c: to2(f, cf.o), x: v(cf.x) * *a, y: v(cf.y) * *b, start: ta, sweep: tb - ta }))
        }
        // CUT-CONE (SR1627): over the weight D of conic.rs the section's point is affine in cos t and sin t: a projective circle.
        Curve::Conic(k) => Ok(Seg2::Conic(k.seen(f, ta, tb - ta))),
        // CUT-TORUS (SR1721): the curve itself, seen in the frame.
        Curve::Torus(k) => Ok(Seg2::Ring(crate::torcut::Seen { c: **k, f: *f, start: ta, sweep: tb - ta })),
        _ => Err(Refusal::Unsupported("ellipse or NURBS edge on a planar face in a boolean")),
    }
}

/// A face's classification geometry.
pub(crate) fn face_geo(b: &Brep, fi: u32) -> Result<FaceGeo, Refusal> {
    let face = &b.faces[fi as usize];
    if let Some(f) = plane_frame(face) {
        let mut segs = Vec::new();
        for lp in b.face_loops(fi) {
            for &ce in &b.loops[lp as usize].coedges {
                let e = &b.edges[b.coedges[ce as usize].edge as usize];
                let (ta, tb) = b.coedge_range(ce);
                segs.push(seg2(&f, &e.curve, ta, tb)?);
            }
        }
        return Ok(FaceGeo::Planar { f, segs });
    }
    if crate::trim::is_cut(b, fi) {
        let loops = crate::trim::unrolled(b, fi)?;
        // CUT-CROSS (SR1562): a face with a cross section is read from its pieces, not from cells.
        let cells = if crate::trim::is_traced(b, fi) { Vec::new() } else { crate::trim::cells_of(&loops)? };
        let rd = face.uv.and_then(|uv| crate::trim::Round::face(&face.surface, &uv)).ok_or(Refusal::BadRef { what: "cut face on another surface" })?;
        return Ok(FaceGeo::Trimmed { surface: face.surface, pieces: loops, cells, rd });
    }
    Ok(match face.uv {
        Some(uv) => FaceGeo::Box { surface: face.surface, uv },
        None => FaceGeo::Other,
    })
}

/// The angle of `th` along an arc from its start, in its sweep sense, in [0, 2π).
fn arc_rel(k: &Arc2, th: f64) -> f64 {
    if k.sweep >= 0.0 { wrap(th - k.start) } else { wrap(k.start - th) }
}

pub(crate) fn seg_dist(s: &Seg2, q: Vec2) -> f64 {
    match s {
        Seg2::Line(a, b) => {
            let d = *b - *a;
            let l2 = d.mag_sq();
            let t = if l2 > 0.0 { ((q - *a).dot(d) / l2).max(0.0).min(1.0) } else { 0.0 };
            (q - (*a + d * t)).mag()
        }
        Seg2::Arc(k) => {
            let v = q - k.centre;
            if arc_rel(k, libm::atan2(v.y, v.x)) <= libm::fabs(k.sweep) {
                libm::fabs(v.mag() - k.radius)
            } else {
                (q - s.start()).mag().min((q - s.end()).mag())
            }
        }
        Seg2::Oval(k) => oval_dist(k, q),
        Seg2::Conic(k) => k.dist(q),
        Seg2::Ring(k) => k.dist(q),
    }
}

/// CUT-SLOPE (SR1626): the angle of `t` along an ellipse's arc from its start, in its sweep sense, in [0, 2 pi).
fn oval_rel(k: &Oval2, t: f64) -> f64 {
    if k.sweep >= 0.0 { wrap(t - k.start) } else { wrap(k.start - t) }
}

/// CUT-SLOPE (SR1626): the distance to an ellipse's arc: its ends, and its nearest point from the point's own angle, moved along
/// the tangent until it settles (exact near the curve, which is where it is asked within Tol).
fn oval_dist(k: &Oval2, q: Vec2) -> f64 {
    let v = k.unit(q - k.c);
    let mut t = libm::atan2(v.y, v.x);
    for _ in 0..4 {
        let d = k.y * libm::cos(t) - k.x * libm::sin(t);
        t += (q - k.at(t)).dot(d) / d.dot(d);
    }
    let ends = (q - k.at(k.start)).mag().min((q - k.at(k.start + k.sweep)).mag());
    if oval_rel(k, t) <= libm::fabs(k.sweep) { ends.min((q - k.at(t)).mag()) } else { ends }
}

fn sign(p: Predicate) -> Option<i8> {
    match p {
        Predicate::Positive => Some(1),
        Predicate::Negative => Some(-1),
        _ => None,
    }
}

/// The hits of the ray q + s·d (d unit, s > Tol.lin) on one piece, pushed into `out`. Returns false when the ray is
/// ambiguous at this piece: through or within Tol of one of its ends, tangent to an arc, along a line, starting on it,
/// or an `Uncertain` predicate.
fn ray_hits(seg: &Seg2, q: Vec2, d: Vec2, tol: Tol, out: &mut Vec<f64>) -> bool {
    let Ok(ray) = Line2::new(q, d) else { return false };
    let d = ray.dir;
    match seg {
        Seg2::Line(a, b) => {
            let q2 = q + d;
            let (sa, sb) = (sign(orient2d(q, q2, *a)), sign(orient2d(q, q2, *b)));
            let (Some(sa), Some(sb)) = (sa, sb) else {
                // An end on the ray's line (or undecided): ambiguous when that end is not behind q.
                let ahead = |p: Vec2| (p - q).dot(d) > -tol.lin;
                let za = sa.is_none() && ahead(*a);
                let zb = sb.is_none() && ahead(*b);
                return !(za || zb);
            };
            if sa == sb {
                return true;
            }
            let Some(so) = sign(orient2d(q, *a, *b)) else { return false };
            let Ok(edge) = Line2::through(*a, *b) else { return false };
            let LineLine2::Point { t: s, .. } = line_line2(&ray, &edge, tol) else { return false };
            if so != sb {
                return true;
            }
            let h = q + d * s;
            if s <= tol.lin || (h - *a).mag() <= tol.lin || (h - *b).mag() <= tol.lin {
                if s > tol.lin {
                    out.push(s);
                }
                return false;
            }
            out.push(s);
            true
        }
        Seg2::Arc(k) => {
            let Ok(circle) = Circle2::new(k.centre, k.radius) else { return false };
            let tu = tol.lin / k.radius;
            let full = libm::fabs(k.sweep) >= TAU - tu;
            let in_arc = |s: f64| {
                let h = q + d * s - k.centre;
                let rel = arc_rel(k, libm::atan2(h.y, h.x));
                let near_end = rel <= tu || rel >= TAU - tu || libm::fabs(rel - libm::fabs(k.sweep)) <= tu;
                (rel <= libm::fabs(k.sweep), near_end && (!full || rel <= tu || rel >= TAU - tu))
            };
            let at = |p: Vec2| (p - q).dot(d);
            let (p0, p1) = match line_circle2(&ray, &circle, tol) {
                LineCircle::Miss => return true,
                LineCircle::Tangent(p) => {
                    // Tangent: ambiguous when the touch point is ahead and on the arc.
                    let s = at(p);
                    return !(s > -tol.lin && (in_arc(s).0 || in_arc(s).1));
                }
                LineCircle::Two(p0, p1) => (p0, p1),
            };
            let mut clean = true;
            for s in [at(p0), at(p1)] {
                if s <= -tol.lin {
                    continue;
                }
                let (on, near) = in_arc(s);
                if s <= tol.lin {
                    if on || near {
                        clean = false;
                    }
                    continue;
                }
                if near {
                    clean = false;
                }
                if on {
                    out.push(s);
                }
            }
            clean
        }
        // CUT-SLOPE (SR1626): the arc's rules on the unit circle of the ellipse's own frame, where the ray keeps its parameter; the
        // bands are Tol.lin in the plane at least.
        Seg2::Oval(k) => {
            let (p, e) = (k.unit(q - k.c), k.unit(d));
            let (tl, l2) = (tol.lin / k.thin(), e.dot(e));
            let mid = -p.dot(e) / l2;
            let h = (p + e * mid).mag();
            let near = |t: f64| {
                let (rel, tu) = (oval_rel(k, t), tl);
                let end = rel <= tu || rel >= TAU - tu || libm::fabs(rel - libm::fabs(k.sweep)) <= tu;
                (rel <= libm::fabs(k.sweep), end)
            };
            let ang = |s: f64| {
                let x = p + e * s;
                libm::atan2(x.y, x.x)
            };
            if h > 1.0 + tl {
                return true;
            }
            if h >= 1.0 - tl {
                let (on, end) = near(ang(mid));
                return !(mid > -tol.lin && (on || end));
            }
            let half = libm::sqrt((1.0 - h * h) / l2);
            let mut clean = true;
            for s in [mid - half, mid + half] {
                if s <= -tol.lin {
                    continue;
                }
                let (on, end) = near(ang(s));
                if s <= tol.lin {
                    clean &= !(on || end);
                    continue;
                }
                clean &= !end;
                if on {
                    out.push(s);
                }
            }
            clean
        }
        Seg2::Conic(k) => k.ray(q, d, tol, out),
        Seg2::Ring(k) => k.ray(q, d, tol, out),
    }
}

const DIRS2: [f64; 5] = [0.3711, 1.9123, 3.3547, 4.4321, 5.7781];

/// A 2D point against the region the pieces bound (outer counter-clockwise, holes clockwise).
pub(crate) fn where2(segs: &[Seg2], q: Vec2, tol: Tol) -> Result<Where, Refusal> {
    if segs.iter().any(|s| seg_dist(s, q) <= tol.lin) {
        return Ok(Where::Boundary);
    }
    let mut hits = Vec::new();
    for &a in &DIRS2 {
        let d = Vec2::new(libm::cos(a), libm::sin(a));
        hits.clear();
        if segs.iter().all(|s| ray_hits(s, q, d, tol, &mut hits)) {
            return Ok(if hits.len() % 2 == 1 { Where::Inside } else { Where::Outside });
        }
    }
    Err(Refusal::Undecidable)
}

/// A point strictly inside the region the pieces bound: from a point of a piece, half way along its inward normal to
/// the nearest boundary hit. The longest piece's midpoint first; a ray that is ambiguous (through a vertex) moves to
/// the next fixed fraction along the piece, then to the next piece by length; so does one whose point is not clear of every
/// piece by twice Tol.lin (SR1871). Only when every ray is ambiguous is the first with a clear point taken, and only when no
/// point is clear the first there was, which the callers refuse.
pub(crate) fn inner_point(segs: &[Seg2], tol: Tol) -> Result<Vec2, Refusal> {
    const FRACS: [f64; 5] = [0.5, 0.381966, 0.618034, 0.271, 0.729];
    let len = |s: &Seg2| match s {
        Seg2::Line(a, b) => (*b - *a).mag(),
        Seg2::Arc(k) => k.radius * libm::fabs(k.sweep),
        Seg2::Oval(k) => k.wide() * libm::fabs(k.sweep),
        Seg2::Conic(k) => k.len(),
        Seg2::Ring(k) => k.len(),
    };
    let mut order: Vec<usize> = (0..segs.len()).filter(|&i| len(&segs[i]) > tol.lin).collect();
    order.sort_by(|&x, &y| len(&segs[y]).partial_cmp(&len(&segs[x])).unwrap_or(core::cmp::Ordering::Equal));
    let (mut fallback, mut close, mut closer): (Option<Vec2>, Option<Vec2>, Option<Vec2>) = (None, None, None);
    let mut hits = Vec::new();
    for &i in &order {
        for &fr in &FRACS {
            let (m, n) = match &segs[i] {
                Seg2::Line(a, b) => {
                    let d = *b - *a;
                    (*a + d * fr, Vec2::new(-d.y, d.x) * (1.0 / d.mag()))
                }
                Seg2::Arc(k) => {
                    let th = k.start + k.sweep * fr;
                    let e = Vec2::new(libm::cos(th), libm::sin(th));
                    (k.centre + e * k.radius, if k.sweep > 0.0 { -e } else { e })
                }
                Seg2::Oval(k) => {
                    let t = k.start + k.sweep * fr;
                    let w = k.way(t);
                    (k.at(t), Vec2::new(-w.y, w.x) * (1.0 / w.mag()))
                }
                Seg2::Conic(k) => {
                    let t = k.start + k.sweep * fr;
                    let w = k.way(t);
                    (k.at(t), Vec2::new(-w.y, w.x) * (1.0 / w.mag()))
                }
                Seg2::Ring(k) => {
                    let t = k.start + k.sweep * fr;
                    let w = k.way(t);
                    (k.at(t), Vec2::new(-w.y, w.x) * (1.0 / w.mag()))
                }
            };
            hits.clear();
            let mut clean = true;
            for (j, s) in segs.iter().enumerate() {
                // The ray starts on its own piece: a line cannot be hit again, an arc only at its far side.
                let ok = ray_hits(s, m, n, tol, &mut hits);
                if j != i && !ok {
                    clean = false;
                }
            }
            let near = hits.iter().copied().fold(f64::INFINITY, f64::min);
            if !near.is_finite() {
                continue;
            }
            let p = m + n * (near * 0.5);
            // CORNER-HOLE (LEDGER SR1871): a ray by a joint, told to one side of it by rounding, meets neither edge there, and the middle of what it
            // crossed may be the joint itself: only a point clear of every edge (SR1814's rule for a round face) and inside by where2's own rays.
            let clear = !segs.iter().any(|s| seg_dist(s, p) <= 2.0 * tol.lin) && where2(segs, p, tol) == Ok(Where::Inside);
            if clean && clear {
                return Ok(p);
            }
            let place = if clear { &mut fallback } else if clean { &mut close } else { &mut closer };
            place.get_or_insert(p);
        }
    }
    fallback.or(close).or(closer).ok_or(Refusal::BadRef { what: "boolean region without a far side" })
}

/// The signed area of a cycle of pieces (build.rs's term).
pub(crate) fn area2(segs: &[Seg2]) -> f64 {
    segs.iter().map(Seg2::area_term).sum()
}

/// The tangent angle of a piece at its start, in (−π, π].
pub(crate) fn start_angle(s: &Seg2) -> f64 {
    match s {
        Seg2::Line(a, b) => libm::atan2(b.y - a.y, b.x - a.x),
        Seg2::Arc(k) => {
            let th = k.start + if k.sweep > 0.0 { FRAC_PI_2 } else { -FRAC_PI_2 };
            libm::atan2(libm::sin(th), libm::cos(th))
        }
        Seg2::Oval(k) => {
            let w = k.way(k.start);
            libm::atan2(w.y, w.x)
        }
        Seg2::Conic(k) => {
            let w = k.way(k.start);
            libm::atan2(w.y, w.x)
        }
        Seg2::Ring(k) => {
            let w = k.way(k.start);
            libm::atan2(w.y, w.x)
        }
    }
}

/// The signed bend of a segment at its start, left positive: 0 on a line, 1 / r on an arc, a flat's section of a torus by torcut.rs, an ellipse by its own (WEB-FOOT, SR1989: a
/// rounding cut off at a slope, against the flat it touches); None on a parabola or hyperbola.
pub(crate) fn start_bend(s: &Seg2) -> Option<f64> {
    match s {
        Seg2::Line(..) => Some(0.0),
        Seg2::Arc(k) => Some(k.sweep.signum() / k.radius),
        // Its second derivative is the way to its middle.
        Seg2::Oval(k) => {
            let w = k.way(k.start);
            Some(w.cross(k.c - k.at(k.start)) / libm::pow(w.mag(), 3.0))
        }
        Seg2::Conic(_) => None,
        Seg2::Ring(k) => k.bend(),
    }
}

/// A point already on a curved face's surface against its uv box. MESH-QUADRIC (SR1522): a cone, sphere or torus face
/// by [`in_rev_box`].
fn in_box(s: &Surface, uv: &UvBox, p: Vec3, tol: Tol) -> Result<Where, Refusal> {
    let Surface::Cylinder { f, r } = s else {
        return in_rev_box(s, uv, p, tol);
    };
    let (a, b, c) = f.local(p);
    let tu = tol.lin / *r;
    let mut u = libm::atan2(b, a);
    while u < uv.u0 - tu {
        u += TAU;
    }
    while u >= uv.u0 + TAU - tu {
        u -= TAU;
    }
    let inside = u > uv.u0 + tu && u < uv.u1 - tu && c > uv.v0 + tol.lin && c < uv.v1 - tol.lin;
    let near = u >= uv.u0 - tu && u <= uv.u1 + tu && c >= uv.v0 - tol.lin && c <= uv.v1 + tol.lin;
    Ok(if inside {
        Where::Inside
    } else if near {
        Where::Boundary
    } else {
        Where::Outside
    })
}

/// MESH-QUADRIC (LEDGER SR1522): a point on a cone, sphere or torus face against its uv box, the cylinder's rule with
/// each band in the surface's own measure: u's band `tol.lin` over the point's distance from the axis (a point on the
/// axis is a pole or an apex: `Undecidable`, but for an apex past the end of a cone face, which is `Outside`), v's `tol.lin` along a cone's axis or over a sphere's or tube's radius,
/// a torus's v unwrapped like u.
fn in_rev_box(s: &Surface, uv: &UvBox, p: Vec3, tol: Tol) -> Result<Where, Refusal> {
    let (a, b, _) = s.frame().local(p);
    let rho = libm::hypot(a, b);
    let tv = match *s {
        Surface::Sphere { r, .. } => tol.lin / r,
        Surface::Torus { minor, .. } => tol.lin / minor,
        Surface::Cone { .. } => tol.lin,
        _ => return Err(Refusal::Unsupported("a uv box on a plane")),
    };
    if rho <= tol.lin {
        // CSINK-TIP (SR1625): a cone face that stops short of its apex does not hold it, whatever its u. HALF-ROUND-FOOT (LEDGER SR1815): nor a ball
        // face its pole, nor a ring's face the place where its tube reaches the axis. Within Tol of the face's end it is still not known.
        let v = s.uv_raw(p).1;
        let v = if matches!(s, Surface::Torus { .. }) { v + TAU * libm::round(((uv.v0 + uv.v1) * 0.5 - v) / TAU) } else { v };
        if v < uv.v0 - tv || v > uv.v1 + tv {
            return Ok(Where::Outside);
        }
        // BALL-FACE-POLE (SR1933): a ball face that reaches its pole has it for a corner, whatever its u.
        if matches!(s, Surface::Sphere { .. }) {
            return Ok(Where::Boundary);
        }
        return Err(Refusal::Undecidable);
    }
    let tu = tol.lin / rho;
    let (mut u, mut v) = s.uv_raw(p);
    while u < uv.u0 - tu {
        u += TAU;
    }
    while u >= uv.u0 + TAU - tu {
        u -= TAU;
    }
    if matches!(s, Surface::Torus { .. }) {
        while v < uv.v0 - tv {
            v += TAU;
        }
        while v >= uv.v0 + TAU - tv {
            v -= TAU;
        }
    }
    let inside = u > uv.u0 + tu && u < uv.u1 - tu && v > uv.v0 + tv && v < uv.v1 - tv;
    let near = u >= uv.u0 - tu && u <= uv.u1 + tu && v >= uv.v0 - tv && v <= uv.v1 + tv;
    Ok(if inside {
        Where::Inside
    } else if near {
        Where::Boundary
    } else {
        Where::Outside
    })
}

/// Face `slot`'s own test for a point already on its surface: inside its outline, on an edge of it, or outside (RING-TOUCH, SR1717).
pub fn in_face_of(b: &Brep, slot: u32, tol: Tol) -> Result<impl Fn(Vec3) -> Result<Where, Refusal>, Refusal> {
    let g = face_geo(b, slot)?;
    Ok(move |p| in_face(&g, p, tol))
}

/// A point already on a face's surface (within Tol) against the face.
pub(crate) fn in_face(g: &FaceGeo, p: Vec3, tol: Tol) -> Result<Where, Refusal> {
    match g {
        FaceGeo::Planar { f, segs } => where2(segs, to2(f, p), tol),
        FaceGeo::Box { surface, uv } => in_box(surface, uv, p, tol),
        FaceGeo::Other => Err(Refusal::Unsupported("trimmed curved face")),
        FaceGeo::Trimmed { pieces, cells, rd, .. } => in_cut(rd, pieces, cells, p, tol),
    }
}

/// CUT-CURVED (LEDGER SR1559): a point on a cut cylinder or cone face's surface against its region: within Tol.lin of a loop
/// piece (unrolled, measured in millimetres on the cylinder) is `Boundary`, else `Inside` when a cell holds it (each
/// u tried at its three turns, so the seam's two sides are one), else `Outside`.
fn in_cut(rd: &crate::trim::Round, pieces: &[Vec<crate::trim::Piece>], cells: &[UvBox], p: Vec3, tol: Tol) -> Result<Where, Refusal> {
    let (a, b, _) = rd.f.local(p);
    let v = rd.v_of(p);
    if rd.at(v) <= tol.lin {
        // BALL-FACE-POLE (SR1933): a pole the face holds is a corner of it.
        if pieces.iter().flatten().any(|q| q.pole(rd) && q.va * v > 0.0) {
            return Ok(Where::Boundary);
        }
        return Ok(Where::Outside); // the cone's tip, or its other nappe: no cut face reaches it (trim.rs ON_TIP)
    }
    let u = libm::atan2(b, a);
    let cands = [u, u + TAU, u - TAU, u + 2.0 * TAU];
    for &uc in &cands {
        if pieces.iter().flatten().any(|q| crate::trim::piece_dist(q, rd, uc, v) <= tol.lin) {
            return Ok(Where::Boundary);
        }
    }
    if cells.is_empty() {
        for &uc in &cands {
            if crate::trim::holds(pieces, rd, uc, v, tol).ok_or(Refusal::Undecidable)? {
                return Ok(Where::Inside);
            }
        }
        return Ok(Where::Outside);
    }
    for &uc in &cands {
        if cells.iter().any(|c| uc >= c.u0 && uc <= c.u1 && v >= c.v0 && v <= c.v1) {
            return Ok(Where::Inside);
        }
    }
    Ok(Where::Outside)
}

/// The outward unit normal of a plane or cylinder face at a point on it.
pub(crate) fn outward(face: &Face, p: Vec3) -> Result<Vec3, Refusal> {
    let s = if face.reversed { -1.0 } else { 1.0 };
    match face.surface {
        Surface::Plane { f } => Ok(f.z * s),
        Surface::Cylinder { f, .. } => {
            let d = p - f.o;
            Ok((d - f.z * d.dot(f.z)).normalize()? * s)
        }
        // BALL-FACE-POLE (SR1933): a ball's is the way out from its middle, at its poles too.
        Surface::Sphere { f, .. } => Ok((p - f.o).normalize()? * s),
        // MESH-QUADRIC (SR1522): the surface normal at the point's (u, v) (refused at an apex).
        s3 => {
            let (u, v) = s3.uv_raw(p);
            Ok(s3.normal(u, v)? * s)
        }
    }
}

/// A cylinder face's surface as geom_core's cylinder (its axis through f.o along f.z), for geom_core's
/// `line_cylinder` (VUGQUADRIC, SR1325: the closed form that was private here).
pub(crate) fn axis_cylinder(f: &Frame, r: f64) -> Cylinder {
    Cylinder { axis: Line { point: f.o, dir: f.z }, radius: r }
}

/// A point against a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Located {
    In,
    Out,
    /// On this face (its slot).
    On(u32),
}

const DIRS3: [(f64, f64, f64); 7] = [
    (0.5773, 0.3141, 0.7536),
    (-0.2718, 0.8284, 0.4142),
    (0.6180, -0.5257, 0.3090),
    (-0.7071, -0.1234, 0.6545),
    (0.1111, 0.2222, -0.9690),
    (0.8090, 0.4472, -0.3820),
    (-0.3333, -0.6667, -0.5555),
];

/// The faces a point is classified against, with their geometry.
pub(crate) struct Body<'a> {
    pub b: &'a Brep,
    pub faces: Vec<(u32, FaceGeo)>,
}

impl<'a> Body<'a> {
    pub(crate) fn new(b: &'a Brep, faces: impl Iterator<Item = u32>) -> Result<Self, Refusal> {
        let mut v = Vec::new();
        for f in faces {
            v.push((f, face_geo(b, f)?));
        }
        Ok(Body { b, faces: v })
    }

    /// `On` a face, else in or out by ray parity.
    pub(crate) fn locate(&self, p: Vec3, tol: Tol) -> Result<Located, Refusal> {
        for (fi, g) in &self.faces {
            if self.b.faces[*fi as usize].surface.distance(p) <= tol.lin && in_face(g, p, tol)? != Where::Outside {
                return Ok(Located::On(*fi));
            }
        }
        'dirs: for &(x, y, z) in &DIRS3 {
            let ray = Line::new(p, Vec3::new(x, y, z))?;
            let d = ray.dir;
            let mut n = 0u32;
            for (fi, g) in &self.faces {
                let mut cand: Vec<f64> = Vec::new();
                match self.b.faces[*fi as usize].surface {
                    Surface::Plane { f } => match line_plane(&ray, &Plane::from_point_normal(f.o, f.z)?, tol) {
                        LinePlane::InPlane => continue 'dirs,
                        LinePlane::Parallel => continue,
                        LinePlane::Point { t, .. } => {
                            // The Tol band, as before: a hit at t <= tol.lin is behind or at the start, never counted.
                            if t <= tol.lin {
                                continue;
                            }
                            // The exact side of p (orient3d is positive below the plane through o, o + x, o + y,
                            // i.e. against z): the hit is ahead only when p lies on the side d leaves from. An
                            // `Uncertain` side, or one that disagrees with the parameter, is ambiguous.
                            let ahead = match orient3d(f.o, f.o + f.x, f.o + f.y, p) {
                                Predicate::Positive => f.z.dot(d) > 0.0,
                                Predicate::Negative => f.z.dot(d) < 0.0,
                                Predicate::Zero | Predicate::Uncertain(_) => false,
                            };
                            if !ahead {
                                continue 'dirs;
                            }
                            cand.push(t);
                        }
                    },
                    // VUGQUADRIC (SR1325): geom_core's `line_cylinder` (the closed form moved there).
                    Surface::Cylinder { f, r } => match line_cylinder(&ray, &axis_cylinder(&f, r), tol) {
                        LineCylinder::Miss => continue,
                        LineCylinder::On => continue 'dirs,
                        LineCylinder::Tangent(s) => {
                            if s > -tol.lin && in_face(g, p + d * s, tol)? != Where::Outside {
                                continue 'dirs;
                            }
                            continue;
                        }
                        LineCylinder::Two(s0, s1) => cand = alloc::vec![s0, s1],
                    },
                    // MESH-QUADRIC (SR1522): geom_core's `line_revolution`; a touch on the face is ambiguous, as the
                    // cylinder's tangent is.
                    surf => {
                        let rev = surf.revolution().ok_or(Refusal::Unsupported("a cone of zero slope"))?;
                        match line_revolution(&ray, &rev, tol) {
                            LineRevolution::On => continue 'dirs,
                            LineRevolution::Hits(h) => {
                                for (s, touch) in h {
                                    // SR1721: a ring narrower than its tube has an inside sheet too, which no face has.
                                    if matches!(surf, Surface::Torus { .. }) && surf.distance(p + d * s) > tol.lin {
                                        continue;
                                    }
                                    if touch {
                                        if s > -tol.lin && in_face(g, p + d * s, tol)? != Where::Outside {
                                            continue 'dirs;
                                        }
                                    } else {
                                        cand.push(s);
                                    }
                                }
                            }
                        }
                    }
                }
                for s in cand {
                    if s <= tol.lin {
                        continue;
                    }
                    match in_face(g, p + d * s, tol) {
                        Ok(Where::Inside) => n += 1,
                        Ok(Where::Outside) => {}
                        Ok(Where::Boundary) | Err(Refusal::Undecidable) => continue 'dirs,
                        Err(e) => return Err(e),
                    }
                }
            }
            return Ok(if n % 2 == 1 { Located::In } else { Located::Out });
        }
        Err(Refusal::Undecidable)
    }
}

/// Every face of every solid's shells.
pub(crate) fn all_faces(b: &Brep) -> Vec<u32> {
    let mut v = Vec::new();
    for s in &b.solids {
        for &sh in &s.shells {
            v.extend(b.shells[sh as usize].faces.iter().copied());
        }
    }
    v
}

/// A sub-face's sample `p` with outward normal `n` against a body.
pub(crate) fn class_of(body: &Body, p: Vec3, n: Vec3, tol: Tol) -> Result<Class, Refusal> {
    Ok(match body.locate(p, tol)? {
        Located::In => Class::In,
        Located::Out => Class::Out,
        Located::On(f) => {
            if outward(&body.b.faces[f as usize], p)?.dot(n) > 0.0 {
                Class::OnSame
            } else {
                Class::OnOpposite
            }
        }
    })
}

/// Where a point lies against a solid: on its boundary, inside or outside (ray parity over plane and cylinder faces).
pub fn point_in_solid(b: &Brep, p: Vec3, tol: Tol) -> Result<Where, Refusal> {
    let body = Body::new(b, all_faces(b).into_iter())?;
    Ok(match body.locate(p, tol)? {
        Located::In => Where::Inside,
        Located::Out => Where::Outside,
        Located::On(_) => Where::Boundary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HALF-ROUND-FOOT (SR1815): a place on the axis against a face that ends near it: in by more than the tolerance, out by more, and at the end, where it is
    /// not known. The same rule for a ball (a pole), a ring whose tube reaches the axis, and a cone (its tip).
    #[test]
    fn a_place_on_the_axis_is_told_from_the_faces_end() {
        let f = Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap();
        let at = |z: f64| Vec3::Z * z;
        // Each surface, the point, its v, and the length on the face of a unit of v.
        let all = [
            (Surface::Sphere { f, r: 5.0 }, at(5.0), core::f64::consts::PI / 2.0, 5.0),
            (Surface::Torus { f, major: 6.0, minor: 6.0 }, at(0.0), core::f64::consts::PI, 6.0),
            (Surface::Cone { f, r0: 4.0, k: -1.0 }, at(4.0), 4.0, 1.0),
        ];
        for (s, p, v, unit) in all {
            let told = |short: f64| in_rev_box(&s, &UvBox { u0: 0.0, u1: core::f64::consts::TAU, v0: v - 1.0, v1: v - short / unit }, p, Tol::DEFAULT);
            for short in [1.1e-6, 1e-3, 1.0] {
                assert_eq!(told(short), Ok(Where::Outside), "{s:?}, {short} mm short");
            }
            for short in [0.9e-6, 0.0, -0.9e-6, -1.1e-6, -0.5] {
                // Old -> new for the ball's row (BALL-FACE-POLE, SR1933): Undecidable; its pole is a corner of the face.
                let want = if matches!(s, Surface::Sphere { .. }) { Ok(Where::Boundary) } else { Err(Refusal::Undecidable) };
                assert_eq!(told(short), want, "{s:?}, {short} mm short");
            }
        }
    }
}
