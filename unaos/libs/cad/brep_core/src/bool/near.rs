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

/// CUT-BALL-FACE (LEDGER SR1930): the same of an edge that is neither straight nor round against a ball face.
pub const BALL_NEAR: &str = "the edge of a cut runs into, or within the tolerance of, a ball face of the other body, where no exact point is known: that \
                             cut is not built yet: move it clear of the ball, or make that cut first";

/// FLANGE-ON-BEND (LEDGER SR1753): what a straight pipe wall laid over a bend's own says.
pub const OVER_BEND: &str = "a straight round wall runs along the bend of a pipe, and the two part a little more with every millimetre: \
                             draw the flange or the collar outward from the end of the bend, or give the bend a straight end, a line before \
                             the arc in its path";

/// FLANGE-ON-BEND (SR1753): whether a cylinder and a torus are a straight pipe's wall and a bend's that it runs on from or lies over: the
/// axis touches the ring's own middle circle.
pub(super) fn along_bend(a: &Surface, b: &Surface, tol: Tol) -> bool {
    let (Surface::Torus { f, major, .. }, Surface::Cylinder { f: c, .. }) = (if a.kind() == SurfaceKind::Torus { (*a, *b) } else { (*b, *a) }) else { return false };
    let (_, _, h) = f.local(c.o);
    let from = c.o - f.o - f.z * h;
    let away = from - c.z * from.dot(c.z);
    libm::fabs(c.z.dot(f.z)) <= tol.ang && libm::fabs(h) <= tol.lin && libm::fabs(away.mag() - major) <= tol.lin
}

/// The faces of each of two bodies: the body, a face of it, and each face's edges.
type Of<'a> = (&'a Brep, usize, &'a [Vec<u32>]);

/// FLANGE-ON-BEND (LEDGER SR1753): whether two round faces share a whole rim and lie on either side of its flat: then they meet in that rim and
/// nowhere else, whatever their surfaces do further on. Which side a face lies on is read off its box, exactly.
pub(super) fn back_to_back(a: Of, b: Of, tol: Tol) -> bool {
    let rims = |(s, fi, fedges): Of| -> Vec<(Frame, f64)> {
        fedges[fi].iter().filter_map(|&e| {
            let e = &s.edges[e as usize];
            match e.curve {
                Curve::Circle { f, r } if libm::fabs(e.t1 - e.t0) >= TAU - tol.ang => Some((f, r)),
                _ => None,
            }
        }).collect()
    };
    let theirs = rims(b);
    rims(a).iter().any(|(f, r)| {
        theirs.iter().any(|(g, q)| g.o.dist(f.o) <= tol.lin && g.z.cross(f.z).mag() <= tol.ang && libm::fabs(q - r) <= tol.lin)
            && matches!((side(a, f, tol), side(b, f, tol)), (Some(x), Some(y)) if x != y)
    })
}

/// Which side of the flat of rim `rim` its face lies on: true for the side the rim's axis points to. `None` when it lies on both, or is not read.
fn side((s, fi, _): Of, rim: &Frame, tol: Tol) -> Option<bool> {
    let face = &s.faces[fi];
    let (uv, g) = (face.uv?, face.surface.frame());
    let up = g.z.dot(rim.z);
    let height = (rim.o - g.o).dot(g.z);
    // The run of the face along the way the rim's flat faces, from the flat: a rim about the face's own axis, or a bend's end.
    let (lo, hi, way) = match face.surface {
        Surface::Cylinder { .. } | Surface::Cone { .. } if libm::fabs(up) >= 1.0 - tol.ang => (uv.v0 - height, uv.v1 - height, up > 0.0),
        // A torus's circle about its tube at angle u: the flat holds the ring's axis, and a face that turns no more than half way from it
        // keeps to one side.
        Surface::Torus { .. } if libm::fabs(up) <= tol.ang && uv.u1 - uv.u0 <= PI => {
            let (x, y, _) = g.local(rim.o);
            let at = |u: f64| libm::fabs(libm::remainder(libm::atan2(y, x) - u, TAU)) <= tol.ang;
            let ahead = |u: f64| (g.y * libm::cos(u) - g.x * libm::sin(u)).dot(rim.z) > 0.0;
            if at(uv.u0) {
                (0.0, 1.0, ahead(uv.u0))
            } else if at(uv.u1) {
                (-1.0, 0.0, ahead(uv.u1))
            } else {
                return None;
            }
        }
        _ => return None,
    };
    if lo >= -tol.lin {
        Some(way)
    } else if hi <= tol.lin {
        Some(!way)
    } else {
        None
    }
}

/// CUT-TORUS (SR1721): whether a face pair is a torus and a flat or a cylinder.
pub(super) fn ring_pair(a: &Surface, b: &Surface) -> bool {
    use SurfaceKind::{Cylinder, Plane, Torus};
    matches!((a.kind(), b.kind()), (Torus, Plane | Cylinder) | (Plane | Cylinder, Torus))
}

/// SPOKE (LEDGER SR1755): two faces' surfaces through the closed-form table, a round cut square to a ring asked for only on the side of the
/// tube the ring's face has: a hole through a shaft's rounded end is wider than the ring's inner side, which is no part of the shaft.
pub(super) fn meet_of(a: &Face, b: &Face, tol: Tol) -> Result<Intersection, Refusal> {
    // SLANTED-ROUND (SR1813): a cylinder that leans to the ring, by the two faces themselves.
    if crate::lean::leans(&a.surface, &b.surface, tol) {
        return crate::lean::sections(a, b, tol).map(|cs| if cs.is_empty() { Intersection::Empty } else { Intersection::Curves(cs) });
    }
    let sides = |f: &Face| match (f.surface, f.uv) {
        // Whether the box reaches past the tube's top or bottom to the side whose middle is at angle `at`.
        (Surface::Torus { .. }, Some(uv)) => Some([0.0, PI].map(|at| {
            let near = at + TAU * libm::round(((uv.v0 + uv.v1) * 0.5 - at) / TAU);
            uv.v0 < near + PI * 0.5 - tol.ang && uv.v1 > near - PI * 0.5 + tol.ang
        })),
        _ => None,
    };
    let asked = sides(a).or(sides(b)).and_then(|s| crate::spoke::square_cuts(&a.surface, &b.surface, s, tol));
    match asked {
        Some(cs) => cs.map(|cs| if cs.is_empty() { Intersection::Empty } else { Intersection::Curves(cs) }),
        // HALF-ROUND-KEY (SR1935): two rounds neither of which passes through the other, by the two faces themselves.
        None => match intersect(&a.surface, &b.surface, tol) {
            Err(e @ Refusal::NotClosedForm { .. }) if crate::cylcyl::two_rounds(&a.surface, &b.surface) => match crate::cylcyl::faced(a, b, tol) {
                Ok(cs) => Ok(Intersection::Curves(cs)),
                Err(by) => Err(by.map_or(e, crate::cylcyl::past_side)),
            },
            // HALF-ROUND-KEY (SR1936): the same of a taper, walked round it.
            Err(e @ Refusal::Unsupported(crate::conecyl::BREAKS_OUT)) => match crate::conewalk::faced(a, b, tol) {
                Ok(cs) => Ok(Intersection::Curves(cs)),
                Err(by) => Err(by.map_or(e, crate::cylcyl::past_side)),
            },
            x => x,
        },
    }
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

/// SPOKE (LEDGER SR1755): where a rounding's own seam (a circle about its tube) runs through a round cut square to the ring, at any angle to it
/// ([`ring_in`]). `None` for any other edge or surface.
pub(super) fn seam_in(b: &Brep, ei: usize, s: &Surface, tol: Tol) -> Option<Vec<(f64, bool)>> {
    let (Curve::Circle { f: cf, r }, Surface::Cylinder { f, r: hole }) = (&b.edges[ei].curve, s) else { return None };
    let of = b.coedges.iter().filter(|c| c.edge == ei as u32).any(|c| match b.faces[b.loops[c.loop_ as usize].face as usize].surface {
        Surface::Torus { f: g, .. } => libm::fabs(g.z.dot(cf.z)) <= tol.ang && libm::fabs(g.z.dot(f.z)) <= tol.ang,
        _ => false,
    });
    of.then(|| ring_in(cf, *r, f, *hole, tol))
}

/// SLANTED-MOUTH-RIM (LEDGER SR1727), SLANTED-EDGE (SR1811): where circle (`cf`, `r`) meets the cylinder of axis `f.z` and radius `hole`, whichever way either stands: the zeros of
/// |P(t) off the axis|^2 - hole^2, a wave of two turns (at most four). Over a stretch of half-width h about its middle the wave moves by at most
/// L1 h and its slope by at most L2 h, so a stretch is empty, or holds one crossing (halved to rounding), or is halved itself; one that comes to
/// less than Tol.lin undecided is a touch.
pub(super) fn ring_in(cf: &Frame, r: f64, f: &Frame, hole: f64, tol: Tol) -> Vec<(f64, bool)> {
    oval_in(cf, r, r, f, hole, tol)
}

/// HALF-ROUND-KEY (LEDGER SR1936): where a circle that leans to a cone's axis meets the cone: the rim of a disc set across a taper. The zeros of
/// x^2 + y^2 - (r0 + k h)^2 along it, a wave of two turns, bracketed as [`oval_in`]'s; those on the other nappe are on no face.
pub(super) fn ring_on_cone(cf: &Frame, r: f64, f: &Frame, r0: f64, k: f64, tol: Tol) -> Vec<(f64, bool)> {
    let wide = |t: f64| {
        let (x, y, h) = f.local(cf.o + (cf.x * libm::cos(t) + cf.y * libm::sin(t)) * r);
        (libm::hypot(x, y), r0 + k * h)
    };
    let gap = |t: f64| {
        let (a, b) = wide(t);
        (a - b) * (a + b)
    };
    // Its terms, off five samples, and so its slope and the most its slope and its bend can be.
    let at: Vec<f64> = (0..5).map(|i| gap(TAU * i as f64 / 5.0)).collect();
    let term = |n: usize| {
        let on = |g: fn(f64) -> f64| at.iter().enumerate().map(|(i, v)| v * g(TAU * (n * i % 5) as f64 / 5.0)).sum::<f64>() * 0.4;
        (on(libm::cos), on(libm::sin))
    };
    let (p, q) = (term(1), term(2));
    let slope = |t: f64| p.1 * libm::cos(t) - p.0 * libm::sin(t) + 2.0 * (q.1 * libm::cos(2.0 * t) - q.0 * libm::sin(2.0 * t));
    let (l1, l2) = (libm::hypot(p.0, p.1) + 2.0 * libm::hypot(q.0, q.1), libm::hypot(p.0, p.1) + 4.0 * libm::hypot(q.0, q.1));
    let mut todo: Vec<(f64, f64)> = (0..8).map(|i| (TAU * i as f64 / 8.0, TAU * (i + 1) as f64 / 8.0)).collect();
    let mut out: Vec<(f64, bool)> = Vec::new();
    while let Some((lo, hi)) = todo.pop() {
        let (m, h) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
        if libm::fabs(gap(m)) > l1 * h {
            continue;
        }
        if libm::fabs(slope(m)) > l2 * h {
            let up = gap(lo) > 0.0;
            if up != (gap(hi) > 0.0) {
                let (mut a, mut b) = (lo, hi);
                for _ in 0..60 {
                    let m = (a + b) * 0.5;
                    if (gap(m) > 0.0) == up { a = m } else { b = m }
                }
                out.push(((a + b) * 0.5, false));
            }
        } else if h * r <= tol.lin {
            if !out.iter().any(|x| x.1 && libm::fabs(libm::remainder(x.0 - m, TAU)) <= 16.0 * h) {
                out.push((m, true));
            }
        } else {
            todo.extend([(lo, m), (m, hi)]);
        }
    }
    out.retain(|x| wide(x.0).1 > 0.0);
    out
}

/// EQUAL-ROUNDS (LEDGER SR1816): the same of an ellipse, its half-axes `a` along the frame's x and `b` along its y: a third bore through two that cross.
pub(super) fn oval_in(cf: &Frame, a: f64, b: f64, f: &Frame, hole: f64, tol: Tol) -> Vec<(f64, bool)> {
    let flat = |v: Vec3| Vec2::new(v.dot(f.x), v.dot(f.y));
    let (r, o, x, y) = (a.max(b), flat(cf.o - f.o), flat(cf.x) * a, flat(cf.y) * b);
    let at = |t: f64| o + x * libm::cos(t) + y * libm::sin(t);
    let gap = |t: f64| (at(t).mag() - hole) * (at(t).mag() + hole);
    let slope = |t: f64| 2.0 * at(t).dot(y * libm::cos(t) - x * libm::sin(t));
    let far = o.mag() + r;
    let (l1, l2) = (2.0 * far * r, 2.0 * r * (r + far));
    let mut todo: Vec<(f64, f64)> = (0..8).map(|i| (TAU * i as f64 / 8.0, TAU * (i + 1) as f64 / 8.0)).collect();
    let mut out: Vec<(f64, bool)> = Vec::new();
    while let Some((lo, hi)) = todo.pop() {
        let (m, h) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
        if libm::fabs(gap(m)) > l1 * h {
            continue;
        }
        if libm::fabs(slope(m)) > l2 * h {
            let up = gap(lo) > 0.0;
            if up != (gap(hi) > 0.0) {
                let (mut a, mut b) = (lo, hi);
                for _ in 0..60 {
                    let m = (a + b) * 0.5;
                    if (gap(m) > 0.0) == up { a = m } else { b = m }
                }
                out.push(((a + b) * 0.5, false));
            }
        } else if h * r <= tol.lin {
            // EQUAL-ROUNDS (SR1816): the touch itself, where the wave turns: a few steps along its slope, no farther than an undecided stretch can stand
            // from it. A shallow one is undecided over many stretches.
            let mut t = m;
            for _ in 0..4 {
                let (d, e) = (y * libm::cos(t) - x * libm::sin(t), x * libm::cos(t) + y * libm::sin(t));
                let bend = 2.0 * (d.dot(d) - at(t).dot(e));
                if bend != 0.0 {
                    let far = 2.0 * l2 * h / libm::fabs(bend);
                    t = (t - slope(t) / bend).clamp(m - far, m + far);
                }
            }
            if !out.iter().any(|x| x.1 && libm::fabs(libm::remainder(x.0 - t, TAU)) <= 8.0 * h) {
                out.push((t, true));
            }
        } else {
            todo.extend([(lo, m), (m, hi)]);
        }
    }
    out
}

/// COLLAR-OVER-CUT (LEDGER SR1726): where a flat square to the wall `x.g` crosses the mouth `x` of a hole in that wall: on the ring
/// the flat has on the wall. A hole square to the wall answers in closed form, one at a slant by [`ring_in`] (SLANTED-MOUTH-RIM, SR1727).
/// `None` for a flat that leans.
pub(super) fn mouth_at(x: &crate::cylcyl::CylCyl, flat: &Frame, tol: Tol) -> Result<Option<Vec<(f64, bool)>>, Refusal> {
    if flat.z.cross(x.g.z).mag() > tol.ang {
        return Ok(None);
    }
    let ring = Frame { o: x.g.o + x.g.z * ((flat.o - x.g.o).dot(flat.z) / x.g.z.dot(flat.z)), ..x.g };
    let on = Curve::Circle { f: ring, r: x.big };
    // The hole comes out on the wall's far side too: that is the other mouth.
    let Some(at) = upright(&ring, x.big, &Surface::Cylinder { f: x.f, r: x.r }, tol)? else {
        return Ok(Some(ring_in(&ring, x.big, &x.f, x.r, tol).into_iter().map(|(t, touch)| (on.point(t), touch)).filter(|p| x.mine(p.0)).map(|(p, touch)| (x.param(p), touch)).collect()));
    };
    Ok(Some(at.into_iter().map(|(t, touch)| (on.point(t), touch)).filter(|p| x.dist(p.0) <= tol.lin).map(|(p, touch)| (x.param(p), touch)).collect()))
}

/// COLLAR-OVER-CUT (SR1726): where a line meets an ellipse's edge or two cylinders': on the ellipse's flat, on the smaller cylinder.
pub(super) fn along_wall(l: &Curve, e: &Curve, tol: Tol) -> Result<Vec<(Vec3, bool)>, Refusal> {
    let by = match e {
        Curve::Ellipse { f, .. } => Surface::Plane { f: *f },
        Curve::CylCyl(x) => Surface::Cylinder { f: x.f, r: x.r },
        _ => return Ok(Vec::new()),
    };
    let ts = match (curve_surface(l, &by, tol)?, l, e) {
        (Meet::At(ts), ..) => ts,
        // LINE-IN-FLAT (LEDGER SR1996): a line in the ellipse's own flat (a rounding's edge on a leaning web, and that web's edge on its boss): where the ellipse, drawn as a
        // round, meets it.
        (Meet::On, Curve::Line { o, dir }, Curve::Ellipse { f, a, b }) => {
            let ((x, y, _), (p, q)) = (f.local(*o), (dir.dot(f.x) / a, dir.dot(f.y) / b));
            let (x, y) = (x / a, y / b);
            let (n, m) = (p * p + q * q, p * x + q * y);
            // How far off the round's middle the line passes, as a part of its radius.
            let off = libm::fabs(p * y - q * x) / libm::sqrt(n);
            if libm::fabs(off - 1.0) * a.min(*b) <= tol.lin {
                vec![(-m / n, true)]
            } else if off > 1.0 {
                Vec::new()
            } else {
                let root = libm::sqrt((1.0 - off * off) / n);
                vec![(-m / n - root, false), (-m / n + root, false)]
            }
        }
        _ => return Ok(Vec::new()),
    };
    Ok(ts.into_iter().map(|(t, touch)| (l.point(t), touch)).filter(|p| curve_dist(e, p.0) <= tol.lin).collect())
}

/// A bound on |dP/dt| over [t0, t1]; `None` for a NURBS curve.
fn speed(c: &Curve, t0: f64, t1: f64) -> Option<f64> {
    match c {
        Curve::Line { .. } => Some(1.0),
        Curve::Circle { r, .. } => Some(*r),
        Curve::Ellipse { a, b, .. } => Some(a.max(*b)),
        Curve::CylCyl(c) => Some(c.speed_on(t0, t1)),
        Curve::Conic(c) => Some(c.speed(t0, t1)),
        Curve::ConeCyl(c) => Some(c.speed_on(t0, t1)),
        Curve::Torus(c) => Some(c.speed(t0, t1)),
        Curve::Spoke(c) => Some(c.speed()),
        Curve::Lean(c) => Some(c.speed()),
        Curve::Nurbs(_) => None,
    }
}

/// A conic's bound falls with the interval (its speed grows without end along the curve), and a torus's (torcut.rs); every other curve's is
/// one figure.
fn tighter(c: &Curve, t0: f64, t1: f64, l: f64) -> f64 {
    match c {
        Curve::Conic(c) => c.speed(t0, t1),
        Curve::Torus(c) => c.speed(t0, t1),
        Curve::CylCyl(c) if c.open().is_some() => c.speed_on(t0, t1),
        Curve::ConeCyl(c) if c.span.is_some() => c.speed_on(t0, t1),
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
        Curve::Lean(k) => (k.lo, k.hi),
        Curve::CylCyl(k) => k.open().unwrap_or((0.0, TAU)), // HALF-ROUND-KEY (SR1935)
        Curve::ConeCyl(k) => k.span.unwrap_or((0.0, TAU)), // HALF-ROUND-KEY (SR1936)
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
