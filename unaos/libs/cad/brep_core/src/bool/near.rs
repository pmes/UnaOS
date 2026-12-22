//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core boolean, whether a curve stays clear of a face it has no closed form
//! against (CUT-CROSS, LEDGER SR1562): a cross section's edge against a later body, a circle against a crossing cylinder,
//! an ellipse nobody asked for; and whether a whole curved face does (KEYWAY-END-CORNERS, LEDGER SR1601): the round corner of
//! a cutter deep in the cut, whose sphere or torus has no closed form against the shaft it never comes near.
//!
//! THE BOUND. The distance to a surface changes by at most the distance moved, so over an interval of half-width q (in the
//! parameter) about t the curve keeps |distance(P(t))| - L q from the surface, L a closed-form bound on |dP/dt|. An interval
//! is CLEAR when that is more than Tol.lin, or when P(t) is farther than L q + Tol.lin outside the face's box; otherwise it
//! is halved. Every interval clear: the edge does not meet the face, and that is a proof, not a sample. An interval still
//! not clear at L q <= Tol.lin, or [`BUDGET`] evaluations spent: it cannot be told from a meeting, and the caller refuses.

use super::*;

/// Evaluations of one edge against one face: enough to tell a gap of ten times Tol.lin on any curve measured (tests/cross.rs).
const BUDGET: usize = 1 << 16;

/// The refusal's sentence.
pub const CROSS_NEAR: &str = "an edge where two round faces cross runs into, or within the tolerance of, a face of the other \
                              body; that cut is not built yet: move it clear of the edge, or make that cut first";

/// CUT-SLOPE (SR1626): the same of a flat's sloped edge across a round face.
pub const SLOPE_NEAR: &str = "the edge of a sloped cut across a round face runs into, or within the tolerance of, a round face of the \
                              other body; that cut is not built yet: move it clear of the edge, or make that cut first";

/// CUT-CONE (SR1627): the same of a flat's edge across a cone.
pub const CONE_NEAR: &str = "the edge of a flat cut across a cone runs into, or within the tolerance of, a round face of the other body; \
                             that cut is not built yet: move it clear of the edge, or make that cut first";

/// CONE-CYL (SR1665): the same of the edge where a round hole meets a cone.
pub const TAPER_NEAR: &str = "the edge where a round hole meets a countersink or a taper runs into, or within the tolerance of, a face of the \
                              other body; that cut is not built yet: move it clear of the edge, or make that cut first";

/// CUT-TORUS (SR1721): the same of an edge on a rounding, or of any edge of one body against a rounding of the other.
pub const RING_NEAR: &str = "an edge runs into, or within the tolerance of, a rounded edge of the other body, where no exact point is known: \
                             that cut is not built yet: move it clear of the rounding, or round after the cut";

/// CUT-TORUS (SR1721): whether a face pair is a torus and a flat or a cylinder.
pub(super) fn ring_pair(a: &Surface, b: &Surface) -> bool {
    use SurfaceKind::{Cylinder, Plane, Torus};
    matches!((a.kind(), b.kind()), (Torus, Plane | Cylinder) | (Plane | Cylinder, Torus))
}

/// CUT-TORUS (SR1721): where a circle standing along a cylinder's axis (a rounding's seam against a groove beside it) meets the cylinder:
/// on the lines its flat cuts from it. `None` for a circle that stands any other way.
pub(super) fn upright(cf: &Frame, r: f64, s: &Surface, tol: Tol) -> Result<Option<Vec<(f64, bool)>>, Refusal> {
    let Surface::Cylinder { f, .. } = s else { return Ok(None) };
    if libm::fabs(cf.z.dot(f.z)) > tol.ang {
        return Ok(None);
    }
    let mut out = Vec::new();
    if let Intersection::Curves(ls) = intersect(&Surface::Plane { f: *cf }, s, tol)? {
        let one = ls.len() == 1;
        for l in ls {
            if let Curve::Line { o, dir } = l {
                for (p, touch) in line_circle3(o, dir, cf, r, tol)? {
                    let (x, y, _) = cf.local(p);
                    out.push((libm::atan2(y, x), touch || one));
                }
            }
        }
    }
    Ok(Some(out))
}

/// COLLAR-OVER-CUT (LEDGER SR1726): where a flat square to the wall `x.g` crosses the mouth `x` of a hole square to that wall: on the ring
/// the flat has on the wall. `None` for a hole at a slant: no closed form.
pub(super) fn mouth_at(x: &crate::cylcyl::CylCyl, flat: &Frame, tol: Tol) -> Result<Option<Vec<(f64, bool)>>, Refusal> {
    if flat.z.cross(x.g.z).mag() > tol.ang {
        return Ok(None);
    }
    let ring = Frame { o: x.g.o + x.g.z * ((flat.o - x.g.o).dot(flat.z) / x.g.z.dot(flat.z)), ..x.g };
    let Some(at) = upright(&ring, x.big, &Surface::Cylinder { f: x.f, r: x.r }, tol)? else { return Ok(None) };
    let on = Curve::Circle { f: ring, r: x.big };
    // The hole comes out on the wall's far side too: that is the other mouth.
    Ok(Some(at.into_iter().map(|(t, touch)| (on.point(t), touch)).filter(|p| x.dist(p.0) <= tol.lin).map(|(p, touch)| (x.param(p), touch)).collect()))
}

/// COLLAR-OVER-CUT (SR1726): where a line meets an ellipse's edge or two cylinders': on the ellipse's flat, on the smaller cylinder.
pub(super) fn along_wall(l: &Curve, e: &Curve, tol: Tol) -> Result<Vec<(Vec3, bool)>, Refusal> {
    let by = match e {
        Curve::Ellipse { f, .. } => Surface::Plane { f: *f },
        Curve::CylCyl(x) => Surface::Cylinder { f: x.f, r: x.r },
        _ => return Ok(Vec::new()),
    };
    let Meet::At(ts) = curve_surface(l, &by, tol)? else { return Ok(Vec::new()) };
    Ok(ts.into_iter().map(|(t, touch)| (l.point(t), touch)).filter(|p| curve_dist(e, p.0) <= tol.lin).collect())
}

/// A bound on |dP/dt| over [t0, t1]; `None` for a NURBS curve.
fn speed(c: &Curve, t0: f64, t1: f64) -> Option<f64> {
    match c {
        Curve::Line { .. } => Some(1.0),
        Curve::Circle { r, .. } => Some(*r),
        Curve::Ellipse { a, b, .. } => Some(a.max(*b)),
        Curve::CylCyl(c) => Some(c.speed()),
        Curve::Conic(c) => Some(c.speed(t0, t1)),
        Curve::ConeCyl(c) => Some(c.speed()),
        Curve::Torus(c) => Some(c.speed(t0, t1)),
        Curve::Nurbs(_) => None,
    }
}

/// A conic's bound falls with the interval (its speed grows without end along the curve), and a torus's (torcut.rs); every other curve's is
/// one figure.
fn tighter(c: &Curve, t0: f64, t1: f64, l: f64) -> f64 {
    match c {
        Curve::Conic(c) => c.speed(t0, t1),
        Curve::Torus(c) => c.speed(t0, t1),
        _ => l,
    }
}

fn outside(bx: &Bx, p: Vec3) -> f64 {
    let g = |lo: f64, hi: f64, x: f64| (lo - x).max(x - hi).max(0.0);
    let d = Vec3::new(g(bx.0.x, bx.1.x, p.x), g(bx.0.y, bx.1.y, p.y), g(bx.0.z, bx.1.z, p.z));
    d.mag()
}

/// Whether a whole section curve provably misses one of the two faces' boxes at every point (they are not both reached).
pub(super) fn misses(c: &Curve, a: &Bx, b: &Bx, tol: Tol) -> bool {
    // CUT-CONE (SR1627): a parabola or hyperbola runs to infinity; only its arc no farther from the axis than a box reaches is asked.
    let whole = match c {
        Curve::Conic(k) => {
            let far = |x: &Bx| (0..8).map(|i| Vec3::new([x.0.x, x.1.x][i & 1], [x.0.y, x.1.y][i >> 1 & 1], [x.0.z, x.1.z][i >> 2])).map(|p| {
                let (x, y, _) = k.f.local(p);
                libm::hypot(x, y)
            }).fold(0.0, f64::max);
            match k.within(far(a).min(far(b)) + tol.lin) {
                Some(w) => w,
                None => return true,
            }
        }
        _ => (0.0, TAU),
    };
    let Some(mut l) = speed(c, whole.0, whole.1) else { return false };
    let mut todo = vec![whole];
    for _ in 0..BUDGET {
        let Some((x, y)) = todo.pop() else { return true };
        l = tighter(c, x, y, l);
        let (m, reach) = ((x + y) * 0.5, l * (y - x) * 0.5);
        let p = c.point(m);
        if outside(a, p) > reach + tol.lin || outside(b, p) > reach + tol.lin {
            continue;
        }
        if reach <= tol.lin || (outside(a, p) == 0.0 && outside(b, p) == 0.0) {
            return false;
        }
        todo.push((x, m));
        todo.push((m, y));
    }
    todo.is_empty()
}

/// Pieces of one face tried against one surface.
const PIECES: usize = 1 << 14;

/// How far, at most, a point of `s` lies from the middle of its (u, v) piece `c`: go along v at the middle's u, then round
/// the axis at the end's v. With hu, hv the half-widths, the first leg is hv times the speed along v, the second at most hu
/// times the largest distance from the axis on the piece:
/// - cylinder: v is a length (speed 1), the distance from the axis r;
/// - cone: dS/dv = k e(u) + z, speed sqrt(1 + k^2); the distance |r0 + k v|, linear in v, so largest at an end;
/// - sphere: v the latitude, speed r; the distance r cos v <= r;
/// - torus: v the angle about the tube, speed `minor`; the distance major + minor cos v <= major + minor.
/// A plane has no (u, v) box: None.
fn reach_of(s: &Surface, c: &UvBox) -> Option<f64> {
    let (hu, hv) = ((c.u1 - c.u0) * 0.5, (c.v1 - c.v0) * 0.5);
    Some(match *s {
        Surface::Plane { .. } => return None,
        Surface::Cylinder { r, .. } => hv + hu * r,
        Surface::Cone { r0, k, .. } => hv * libm::sqrt(1.0 + k * k) + hu * libm::fabs(r0 + k * c.v0).max(libm::fabs(r0 + k * c.v1)),
        Surface::Sphere { r, .. } => (hv + hu) * r,
        Surface::Torus { major, minor, .. } => hv * minor + hu * (major + minor),
    })
}

/// SR1601: whether curved face `f` provably stays off the part of surface `s` inside `within`. Its (u, v) box, which bounds
/// it, is halved across its longer side until each piece's middle is farther from `s`, or from the box, than [`reach_of`] the
/// piece plus Tol.lin. One-sided: `true` is a proof, `false` only "not shown" (a piece still undecided at a reach of
/// Tol.lin, or [`PIECES`] middles tried, at most 45 halvings deep from a metre), and the caller then refuses as it did.
pub(super) fn face_clear(f: &Face, s: &Surface, within: &Bx, tol: Tol) -> bool {
    let Some(uv) = f.uv else { return false };
    let mut todo = vec![uv];
    for _ in 0..PIECES {
        let Some(c) = todo.pop() else { return true };
        let Some(reach) = reach_of(&f.surface, &c) else { return false };
        let (um, vm) = ((c.u0 + c.u1) * 0.5, (c.v0 + c.v1) * 0.5);
        let p = f.surface.point(um, vm);
        if s.distance(p) > reach + tol.lin || outside(within, p) > reach + tol.lin {
            continue;
        }
        if reach <= tol.lin {
            return false;
        }
        // The side whose leg of the reach is the longer.
        let flat = UvBox { v0: vm, v1: vm, ..c };
        let round = reach_of(&f.surface, &flat).unwrap_or(0.0);
        if round * 2.0 > reach {
            todo.extend([UvBox { u1: um, ..c }, UvBox { u0: um, ..c }]);
        } else {
            todo.extend([UvBox { v1: vm, ..c }, UvBox { v0: vm, ..c }]);
        }
    }
    todo.is_empty()
}

/// Whether the curve over [t0, t1] provably misses the part of `s` inside the box `within` (module doc).
pub(super) fn clear_of(c: &Curve, t0: f64, t1: f64, s: &Surface, within: &Bx, tol: Tol) -> bool {
    let Some(mut l) = speed(c, t0, t1) else { return false };
    let mut todo = vec![(t0, t1)];
    for _ in 0..BUDGET {
        let Some((a, b)) = todo.pop() else { return true };
        l = tighter(c, a, b, l);
        let (m, reach) = ((a + b) * 0.5, l * (b - a) * 0.5);
        let p = c.point(m);
        if s.distance(p) > reach + tol.lin || outside(within, p) > reach + tol.lin {
            continue;
        }
        if reach <= tol.lin {
            return false;
        }
        todo.push((a, m));
        todo.push((m, b));
    }
    todo.is_empty()
}
