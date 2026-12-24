//! Closed-form intersections with named outcomes. Every epsilon comes from the `Tol` argument (BP-vug-2): a
//! parallel test compares the sine of the angle with `tol.ang`, a coincidence or tangency test compares a distance
//! with `tol.lin`. Raw input that cannot be computed on (a zero-length segment, a zero-area triangle, a
//! non-positive radius) is an `Err(Degenerate)`.
//!
//! VUGQUADRIC (LEDGER SR1325): this is also the one home of the closed-form surface/surface table over the
//! quadric forms (`crate::quadric`) and of the line / cylinder and circle / plane closed forms brep_core calls.

use alloc::vec;
use alloc::vec::Vec;

use crate::bounds::Aabb3;
use crate::prim::{Circle2, Circle3, Line, Line2, Plane, Ray, Segment2};
use crate::quadric::{Conic, Cone, Cylinder, Ellipse3, Hyperbola3, Parabola3, Piece, Revolution, Sphere, Torus};
use crate::tol::{Degenerate, Tol};
use crate::vec::{Vec2, Vec3};

/// Two infinite 2D lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineLine2 {
    /// They cross at `p = a.at(t) = b.at(u)`.
    Point { p: Vec2, t: f64, u: f64 },
    Parallel,
    Coincident,
}

pub fn line_line2(a: &Line2, b: &Line2, tol: Tol) -> LineLine2 {
    let denom = a.dir.cross(b.dir);
    let w = b.point - a.point;
    if denom.abs() <= tol.ang {
        return if a.dir.cross(w).abs() <= tol.lin { LineLine2::Coincident } else { LineLine2::Parallel };
    }
    let t = w.cross(b.dir) / denom;
    let u = w.cross(a.dir) / denom;
    LineLine2::Point { p: a.at(t), t, u }
}

/// Two 2D segments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SegSeg2 {
    Disjoint,
    /// They meet at one point (a crossing, a touch, or a collinear overlap no longer than `tol.lin`).
    Point(Vec2),
    /// Collinear and overlapping along the segment between the two points.
    Overlap(Vec2, Vec2),
}

/// Refuses a segment no longer than `tol.lin` (`Degenerate::ZeroVector`).
pub fn segment_segment2(s1: &Segment2, s2: &Segment2, tol: Tol) -> Result<SegSeg2, Degenerate> {
    if !(s1.a.is_finite() && s1.b.is_finite() && s2.a.is_finite() && s2.b.is_finite()) {
        return Err(Degenerate::NonFinite);
    }
    let r = s1.b - s1.a;
    let s = s2.b - s2.a;
    let (l1, l2) = (r.magnitude(), s.magnitude());
    if l1 <= tol.lin || l2 <= tol.lin {
        return Err(Degenerate::ZeroVector);
    }
    let w = s2.a - s1.a;
    let denom = r.cross(s);
    if (denom / (l1 * l2)).abs() <= tol.ang {
        if (r.cross(w) / l1).abs() > tol.lin {
            return Ok(SegSeg2::Disjoint);
        }
        // Collinear: project s2 onto s1's parameter.
        let l1sq = l1 * l1;
        let t0 = w.dot(r) / l1sq;
        let t1 = (s2.b - s1.a).dot(r) / l1sq;
        let (lo, hi) = (t0.min(t1).max(0.0), t0.max(t1).min(1.0));
        let slack = tol.lin / l1;
        if lo > hi + slack {
            return Ok(SegSeg2::Disjoint);
        }
        if (hi - lo) * l1 <= tol.lin {
            return Ok(SegSeg2::Point(s1.at(((lo + hi) * 0.5).clamp(0.0, 1.0))));
        }
        return Ok(SegSeg2::Overlap(s1.at(lo), s1.at(hi)));
    }
    let t = w.cross(s) / denom;
    let u = w.cross(r) / denom;
    let (et, eu) = (tol.lin / l1, tol.lin / l2);
    if t < -et || t > 1.0 + et || u < -eu || u > 1.0 + eu {
        return Ok(SegSeg2::Disjoint);
    }
    Ok(SegSeg2::Point(s1.at(t.clamp(0.0, 1.0))))
}

/// A line and a plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LinePlane {
    /// They meet at `p = line.at(t)`.
    Point { p: Vec3, t: f64 },
    Parallel,
    InPlane,
}

pub fn line_plane(l: &Line, pl: &Plane, tol: Tol) -> LinePlane {
    let denom = pl.normal.dot(l.dir);
    let dist = pl.signed_distance(l.point);
    if denom.abs() <= tol.ang {
        return if dist.abs() <= tol.lin { LinePlane::InPlane } else { LinePlane::Parallel };
    }
    let t = -dist / denom;
    LinePlane::Point { p: l.at(t), t }
}

/// Two planes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlanePlane {
    /// They meet along this line, its direction `a.normal x b.normal` (normalised).
    Line(Line),
    Parallel,
    Coincident,
}

pub fn plane_plane(a: &Plane, b: &Plane, tol: Tol) -> PlanePlane {
    let dir = a.normal.cross(b.normal);
    let m2 = dir.mag_sq();
    if libm::sqrt(m2) <= tol.ang {
        let gap = if a.normal.dot(b.normal) > 0.0 { a.d - b.d } else { a.d + b.d };
        return if gap.abs() <= tol.lin { PlanePlane::Coincident } else { PlanePlane::Parallel };
    }
    // The point of the line nearest the origin: n1 . p = d1, n2 . p = d2, dir . p = 0.
    let p = (b.normal.cross(dir) * a.d + dir.cross(a.normal) * b.d) / m2;
    match Line::new(p, dir) {
        Ok(l) => PlanePlane::Line(l),
        Err(_) => PlanePlane::Parallel,
    }
}

/// A ray and a triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RayTri {
    /// `p = ray.at(t) = (1 - u - v) a + u b + v c`; edges and vertices count as hits.
    Hit { t: f64, u: f64, v: f64, p: Vec3 },
    Miss,
    /// The ray runs in the triangle's plane direction (within `tol.ang`).
    Parallel,
}

fn tri_degenerate(a: Vec3, b: Vec3, c: Vec3, tol: Tol) -> Result<(Vec3, Vec3, f64), Degenerate> {
    if !(a.is_finite() && b.is_finite() && c.is_finite()) {
        return Err(Degenerate::NonFinite);
    }
    let (e1, e2) = (b - a, c - a);
    let l = e1.magnitude().max(e2.magnitude()).max((c - b).magnitude());
    // The triangle's smallest height (twice the area over the longest edge) must exceed tol.lin.
    if l <= tol.lin || e1.cross(e2).magnitude() / l <= tol.lin {
        return Err(Degenerate::ZeroArea);
    }
    Ok((e1, e2, l))
}

/// Moller-Trumbore. A hit within `tol.lin` of an edge or behind the origin by at most `tol.lin` counts.
pub fn ray_triangle(ray: &Ray, a: Vec3, b: Vec3, c: Vec3, tol: Tol) -> Result<RayTri, Degenerate> {
    let (e1, e2, l) = tri_degenerate(a, b, c, tol)?;
    let pvec = ray.dir.cross(e2);
    let det = e1.dot(pvec);
    if det.abs() <= tol.ang * e1.cross(e2).magnitude() {
        return Ok(RayTri::Parallel);
    }
    let inv = 1.0 / det;
    let tvec = ray.origin - a;
    let u = tvec.dot(pvec) * inv;
    let qvec = tvec.cross(e1);
    let v = ray.dir.dot(qvec) * inv;
    let t = e2.dot(qvec) * inv;
    let slack = tol.lin / l;
    if u < -slack || v < -slack || u + v > 1.0 + slack || t < -tol.lin {
        return Ok(RayTri::Miss);
    }
    Ok(RayTri::Hit { t, u, v, p: ray.at(t) })
}

/// A ray and an axis-aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RayBox {
    /// The ray is inside the box for `t` in `[t_enter, t_exit]`; `t_enter = 0` when the origin is inside.
    Hit { t_enter: f64, t_exit: f64 },
    Miss,
}

/// The slab test; a zero direction component is the in-slab test (never a 0/0). Touching a face is a hit.
pub fn ray_aabb(ray: &Ray, b: &Aabb3) -> RayBox {
    let o = [ray.origin.x, ray.origin.y, ray.origin.z];
    let d = [ray.dir.x, ray.dir.y, ray.dir.z];
    let lo = [b.min.x, b.min.y, b.min.z];
    let hi = [b.max.x, b.max.y, b.max.z];
    let (mut tmin, mut tmax) = (0.0f64, f64::INFINITY);
    for i in 0..3 {
        if d[i] == 0.0 {
            if o[i] < lo[i] || o[i] > hi[i] {
                return RayBox::Miss;
            }
            continue;
        }
        let (mut t1, mut t2) = ((lo[i] - o[i]) / d[i], (hi[i] - o[i]) / d[i]);
        if t1 > t2 {
            core::mem::swap(&mut t1, &mut t2);
        }
        tmin = tmin.max(t1);
        tmax = tmax.min(t2);
        if tmin > tmax {
            return RayBox::Miss;
        }
    }
    RayBox::Hit { t_enter: tmin, t_exit: tmax }
}

/// A ray and a sphere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RaySphere {
    /// The line meets the sphere at `t_near <= t_far`; `t_near < 0` when the origin is inside.
    Hit { t_near: f64, t_far: f64 },
    /// The ray grazes the sphere (closest approach within `tol.lin` of the radius).
    Tangent { t: f64 },
    Miss,
}

pub fn ray_sphere(ray: &Ray, centre: Vec3, radius: f64, tol: Tol) -> Result<RaySphere, Degenerate> {
    if !(centre.is_finite() && radius.is_finite()) {
        return Err(Degenerate::NonFinite);
    }
    if radius <= 0.0 {
        return Err(Degenerate::ZeroRadius);
    }
    let tc = (centre - ray.origin).dot(ray.dir);
    let dist = centre.dist(ray.at(tc));
    if dist > radius + tol.lin {
        return Ok(RaySphere::Miss);
    }
    if (dist - radius).abs() <= tol.lin {
        return Ok(if tc < -tol.lin { RaySphere::Miss } else { RaySphere::Tangent { t: tc } });
    }
    let half = libm::sqrt((radius - dist) * (radius + dist));
    let (t_near, t_far) = (tc - half, tc + half);
    if t_far < -tol.lin {
        return Ok(RaySphere::Miss);
    }
    Ok(RaySphere::Hit { t_near, t_far })
}

/// Two circles in the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CircleCircle {
    /// Two crossings; the first is on the left of the centre line from `a` to `b`.
    Two(Vec2, Vec2),
    Tangent(Vec2),
    /// Apart, outside each other.
    Separate,
    /// One inside the other without touching (or concentric with different radii).
    Contained,
    Coincident,
}

pub fn circle_circle2(a: &Circle2, b: &Circle2, tol: Tol) -> CircleCircle {
    let w = b.centre - a.centre;
    let d = w.magnitude();
    let (r1, r2) = (a.radius, b.radius);
    if d <= tol.lin {
        return if (r1 - r2).abs() <= tol.lin { CircleCircle::Coincident } else { CircleCircle::Contained };
    }
    let u = w / d;
    let outer = r1 + r2;
    let inner = (r1 - r2).abs();
    if d > outer + tol.lin {
        return CircleCircle::Separate;
    }
    if d < inner - tol.lin {
        return CircleCircle::Contained;
    }
    // Distance from a's centre to the chord, along u.
    let along = (d * d + r1 * r1 - r2 * r2) / (2.0 * d);
    if (d - outer).abs() <= tol.lin || (d - inner).abs() <= tol.lin {
        return CircleCircle::Tangent(a.centre + u * along.max(-r1).min(r1));
    }
    let h = libm::sqrt((r1 * r1 - along * along).max(0.0));
    let m = a.centre + u * along;
    CircleCircle::Two(m + u.perp() * h, m - u.perp() * h)
}

/// A 2D line and a circle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineCircle {
    /// Two crossings, in the line's direction order.
    Two(Vec2, Vec2),
    Tangent(Vec2),
    Miss,
}

pub fn line_circle2(l: &Line2, c: &Circle2, tol: Tol) -> LineCircle {
    let tc = (c.centre - l.point).dot(l.dir);
    let q = l.at(tc);
    let dist = c.centre.dist(q);
    if dist > c.radius + tol.lin {
        return LineCircle::Miss;
    }
    if (dist - c.radius).abs() <= tol.lin {
        return LineCircle::Tangent(q);
    }
    let h = libm::sqrt((c.radius - dist) * (c.radius + dist));
    LineCircle::Two(l.at(tc - h), l.at(tc + h))
}

// ---------------------------------------------------------------------------------------------------------------
// VUGQUADRIC (LEDGER SR1325): the closed-form surface/surface table and the curve/surface closed forms brep_core
// held privately (line / cylinder, circle / plane, plane / cylinder, plane / sphere), in this one home. Every band is
// the caller's `Tol`. A branch decision that falls inside the band of a tangent contact (or a contact on the common
// axis, which `SurfaceMeet` cannot carry beside curves) is refused as `Undecided`, never guessed: the
// `Predicate::Uncertain` road. A configuration this table has no closed form for is `SsiRefusal::NotClosedForm`.
// ---------------------------------------------------------------------------------------------------------------

/// A line and a cylinder (moved from brep_core's classify.rs, VUGQUADRIC SR1325).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineCylinder {
    Miss,
    /// The line lies on the cylinder.
    On,
    /// Tangent at `line.at(t)`.
    Tangent(f64),
    /// Crossing at `line.at(t0)` and `line.at(t1)`, `t0 < t1`.
    Two(f64, f64),
}

/// The line against the cylinder by the quadratic in the line's parameter, computed on the components perpendicular
/// to the axis: parallel to the axis within `tol.ang` is `On` (on the surface within `tol.lin`) or `Miss`; a closest
/// approach within `tol.lin` of the radius is `Tangent`.
pub fn line_cylinder(l: &Line, c: &Cylinder, tol: Tol) -> LineCylinder {
    let w = c.axis.dir;
    let o = l.point - c.axis.point;
    let (op, dp) = (o - w * o.dot(w), l.dir - w * l.dir.dot(w));
    let a = dp.mag_sq();
    let lim = tol.ang * l.dir.mag();
    let r = c.radius;
    if a <= lim * lim {
        return if libm::fabs(op.magnitude() - r) <= tol.lin { LineCylinder::On } else { LineCylinder::Miss };
    }
    let s0 = -op.dot(dp) / a;
    let h = (op + dp * s0).magnitude();
    if libm::fabs(h - r) <= tol.lin {
        return LineCylinder::Tangent(s0);
    }
    if h > r {
        return LineCylinder::Miss;
    }
    let half = libm::sqrt(r * r - h * h) / libm::sqrt(a);
    LineCylinder::Two(s0 - half, s0 + half)
}

/// A circle and a plane (moved from brep_core's bool.rs, VUGQUADRIC SR1325); the angles are the caller's own curve
/// parameter `t` of `centre + r (x cos t + y sin t)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CirclePlane {
    /// The circle lies in the plane.
    On,
    Miss,
    /// Touching at angle `t`.
    Tangent(f64),
    /// Crossing at the two angles.
    Two(f64, f64),
}

/// `a cos t + b sin t = c` over the circle's points against the plane; `x`, `y` the caller's orthonormal basis of the
/// circle's plane.
pub fn circle_plane(centre: Vec3, x: Vec3, y: Vec3, r: f64, pl: &Plane, tol: Tol) -> CirclePlane {
    let n = pl.normal;
    let (aa, bb, cc) = (n.dot(x) * r, n.dot(y) * r, -pl.signed_distance(centre));
    let rr = libm::hypot(aa, bb);
    if rr <= tol.ang * r || rr + libm::fabs(cc) <= tol.lin {
        return if libm::fabs(cc) + rr <= tol.lin { CirclePlane::On } else { CirclePlane::Miss };
    }
    if libm::fabs(cc) > rr + tol.lin {
        return CirclePlane::Miss;
    }
    let phi = libm::atan2(bb, aa);
    if libm::fabs(libm::fabs(cc) - rr) <= tol.lin {
        return CirclePlane::Tangent(if cc > 0.0 { phi } else { phi + core::f64::consts::PI });
    }
    let ac = libm::acos((cc / rr).max(-1.0).min(1.0));
    CirclePlane::Two(phi - ac, phi + ac)
}

/// The outcome of a closed-form surface/surface intersection (the surfaces unbounded).
#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceMeet {
    Empty,
    /// One isolated point (a cone's apex in the plane, two cones sharing an apex, a tangent plane / sphere).
    Point(Vec3),
    Coincident,
    Curves(Vec<Conic>),
}

/// A branch decision that falls inside the `Tol` band, refused rather than guessed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undecided {
    /// The surfaces touch tangentially (along a curve or at a point), or are within the band of doing so.
    Tangent,
    /// A contact on the common axis beside curves, or more than one: `SurfaceMeet` carries a point or curves, not both.
    OnAxis,
}

/// Why a closed-form surface/surface intersection gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SsiRefusal {
    Degenerate(Degenerate),
    Undecided(Undecided),
    /// This configuration of the pair has no closed form here (not coaxial; a plane not perpendicular to the axis).
    NotClosedForm,
}

impl From<Degenerate> for SsiRefusal {
    fn from(d: Degenerate) -> Self {
        SsiRefusal::Degenerate(d)
    }
}

/// A plane and a cylinder (moved from brep_core's surface.rs, VUGQUADRIC SR1325): the axis perpendicular to the
/// plane within `tol.ang` is a circle of radius r (normal the plane's); the axis parallel to the plane within
/// `tol.ang` is zero, one (tangent, within `tol.lin`) or two generator lines; otherwise the ellipse centred where the
/// axis meets the plane, semi-minor r across the axis, semi-major r / |n . z|.
pub fn plane_cylinder(pl: &Plane, c: &Cylinder, tol: Tol) -> Result<SurfaceMeet, Degenerate> {
    let n = pl.normal;
    let (co, cz, r) = (c.axis.point, c.axis.dir, c.radius);
    let cosz = n.dot(cz);
    let sin = n.cross(cz).mag();
    if sin <= tol.ang {
        let t = -pl.signed_distance(co) / cosz;
        let centre = co + cz * t;
        return Ok(SurfaceMeet::Curves(vec![Conic::Circle(Circle3 { centre, normal: n, radius: r })]));
    }
    if libm::fabs(cosz) <= tol.ang {
        let delta = pl.signed_distance(co);
        let foot = co - n * delta;
        if libm::fabs(delta) > r + tol.lin {
            return Ok(SurfaceMeet::Empty);
        }
        if libm::fabs(libm::fabs(delta) - r) <= tol.lin {
            return Ok(SurfaceMeet::Curves(vec![Conic::Line(Line { point: foot, dir: cz })]));
        }
        let h = libm::sqrt(r * r - delta * delta);
        let w = n.cross(cz).normalize()?;
        return Ok(SurfaceMeet::Curves(vec![
            Conic::Line(Line { point: foot + w * h, dir: cz }),
            Conic::Line(Line { point: foot - w * h, dir: cz }),
        ]));
    }
    let t = -pl.signed_distance(co) / cosz;
    let centre = co + cz * t;
    let minor_dir = cz.cross(n).normalize()?;
    let major = n.cross(minor_dir);
    Ok(SurfaceMeet::Curves(vec![Conic::Ellipse(Ellipse3 { centre, normal: n, major, a: r / libm::fabs(cosz), b: r })]))
}

/// A plane and a sphere (moved from brep_core's surface.rs, VUGQUADRIC SR1325): the circle (normal the plane's), the
/// tangent point (within `tol.lin`), or empty.
pub fn plane_sphere(pl: &Plane, s: &Sphere, tol: Tol) -> SurfaceMeet {
    let n = pl.normal;
    let delta = pl.signed_distance(s.centre);
    let foot = s.centre - n * delta;
    let r = s.radius;
    if libm::fabs(delta) > r + tol.lin {
        SurfaceMeet::Empty
    } else if libm::fabs(libm::fabs(delta) - r) <= tol.lin {
        SurfaceMeet::Point(foot)
    } else {
        SurfaceMeet::Curves(vec![Conic::Circle(Circle3 { centre: foot, normal: n, radius: libm::sqrt(r * r - delta * delta) })])
    }
}

/// A plane and the double cone: the conic. With `h` the apex's signed distance to the plane, gamma the angle of the
/// plane's normal to the axis and beta = atan(1 / slope) (so the plane is parallel to a generator at gamma = beta):
/// - `|h| > tol.lin`: gamma within `tol.ang` of 0 a circle; gamma < beta an ellipse; gamma within `tol.ang` of beta a
///   parabola (the banded middle, as the circle is the banded middle of the ellipses); gamma > beta a hyperbola, two
///   branches, one on each nappe;
/// - `|h| <= tol.lin` (the plane through the apex): gamma < beta the apex alone (`Point`); gamma > beta two lines
///   through the apex; gamma within `tol.ang` of beta the plane is tangent along a generator: `Undecided::Tangent`.
/// In the plane's frame (x along the axis's tilt e1, y = n x e1, origin the apex's foot) the section is
/// E x^2 - y^2 - 2 q s h c x + h^2 (q c^2 - 1) = 0 with q = 1 + slope^2, c = n . w >= 0, s = |n x w|, E = q s^2 - 1;
/// completing the square gives the centre x0 = q s h c / E and the semi-axes |h| slope / |E| along e1 and
/// |h| slope / sqrt|E| along y.
pub fn plane_cone(pl: &Plane, k: &Cone, tol: Tol) -> Result<SurfaceMeet, SsiRefusal> {
    let n = pl.normal;
    let m = k.slope;
    let w = if n.dot(k.axis) < 0.0 { -k.axis } else { k.axis };
    let h = pl.signed_distance(k.apex);
    let c = n.dot(w);
    let sv = w - n * c;
    let s = sv.magnitude();
    let gamma = libm::atan2(s, c);
    let beta = libm::atan2(1.0, m);
    let q = 1.0 + m * m;
    let foot = k.apex - n * h;
    if libm::fabs(h) <= tol.lin {
        if gamma < beta - tol.ang {
            return Ok(SurfaceMeet::Point(k.apex));
        }
        if gamma <= beta + tol.ang {
            return Err(SsiRefusal::Undecided(Undecided::Tangent));
        }
        let e1 = (sv / s).normalize()?;
        let e2 = n.cross(e1);
        let root = libm::sqrt(q * s * s - 1.0);
        return Ok(SurfaceMeet::Curves(vec![
            Conic::Line(Line::new(foot, e1 + e2 * root)?),
            Conic::Line(Line::new(foot, e1 - e2 * root)?),
        ]));
    }
    if gamma <= tol.ang {
        let t = -h / c;
        return Ok(SurfaceMeet::Curves(vec![Conic::Circle(Circle3 {
            centre: k.apex + w * t,
            normal: n,
            radius: m * libm::fabs(t),
        })]));
    }
    let e1 = (sv / s).normalize()?;
    let ah = libm::fabs(h);
    if libm::fabs(gamma - beta) <= tol.ang {
        // E taken as 0: x = (h^2 (q c^2 - 1) - y^2) / (2 q s h c), opening toward -sign(h) e1.
        let vertex = foot + e1 * (h * (q * c * c - 1.0) / (2.0 * q * s * c));
        let axis = if h > 0.0 { -e1 } else { e1 };
        return Ok(SurfaceMeet::Curves(vec![Conic::Parabola(Parabola3 {
            vertex,
            normal: n,
            axis,
            focal: q * s * ah * c / 2.0,
        })]));
    }
    let e = q * s * s - 1.0;
    let centre = foot + e1 * (q * s * h * c / e);
    let ae = libm::fabs(e);
    let (a, b) = (ah * m / ae, ah * m / libm::sqrt(ae));
    if gamma < beta {
        return Ok(SurfaceMeet::Curves(vec![Conic::Ellipse(Ellipse3 { centre, normal: n, major: e1, a, b })]));
    }
    Ok(SurfaceMeet::Curves(vec![
        Conic::Hyperbola(Hyperbola3 { centre, normal: n, major: e1, a, b }),
        Conic::Hyperbola(Hyperbola3 { centre, normal: n, major: -e1, a, b }),
    ]))
}

/// Two surfaces of revolution about one axis meet in circles: where their meridians (lines and circles in the
/// (t, rho) plane of the axis, mirror included) cross, through the 2D closed forms above (`line_line2`,
/// `line_circle2`, `circle_circle2`). The axes must agree within `tol.ang` and `tol.lin` (a sphere's centre on the
/// axis, a plane's normal along it), else `NotClosedForm`. A crossing at rho > `tol.lin` is a circle (normal the axis
/// direction); at |rho| <= `tol.lin` a point on the axis; a tangent meridian contact is `Undecided::Tangent`; one
/// axis point beside circles, or two, is `Undecided::OnAxis`; coincident meridians are `Coincident`.
pub fn coaxial(a: &Revolution, b: &Revolution, tol: Tol) -> Result<SurfaceMeet, SsiRefusal> {
    let (o, w) = one_axis(a, b, tol)?;
    meridian_meet(o, w, a, b, tol)
}

/// The axis both are about, else `NotClosedForm`.
fn one_axis(a: &Revolution, b: &Revolution, tol: Tol) -> Result<(Vec3, Vec3), SsiRefusal> {
    let (o, w) = match (a.axis(), b.axis()) {
        (Some(x), _) | (None, Some(x)) => x,
        (None, None) => return Err(SsiRefusal::NotClosedForm),
    };
    if !(a.about(o, w, tol.lin, tol.ang) && b.about(o, w, tol.lin, tol.ang)) {
        return Err(SsiRefusal::NotClosedForm);
    }
    Ok((o, w))
}

/// A plane and a torus: with the plane's normal on the axis (within `tol.ang`) the coaxial road (circles); otherwise
/// `NotClosedForm`.
pub fn plane_torus(pl: &Plane, t: &Torus, tol: Tol) -> Result<SurfaceMeet, SsiRefusal> {
    if t.axis.cross(pl.normal).magnitude() > tol.ang {
        return Err(SsiRefusal::NotClosedForm);
    }
    meridian_meet(t.centre, t.axis, &Revolution::Plane(*pl), &Revolution::Torus(*t), tol)
}

/// Two spheres: centres within `tol.lin` are `Coincident` (radii within `tol.lin`) or `Empty`; otherwise the coaxial
/// road about the line through the centres (the radical-plane circle; a tangent pair is `Undecided::Tangent`).
pub fn sphere_sphere(a: &Sphere, b: &Sphere, tol: Tol) -> Result<SurfaceMeet, SsiRefusal> {
    let d = b.centre - a.centre;
    if d.magnitude() <= tol.lin {
        return Ok(if libm::fabs(a.radius - b.radius) <= tol.lin { SurfaceMeet::Coincident } else { SurfaceMeet::Empty });
    }
    meridian_meet(a.centre, d.normalize()?, &Revolution::Sphere(*a), &Revolution::Sphere(*b), tol)
}

/// HALF-ROUND-FOOT (LEDGER SR1815): two surfaces of revolution about one axis: every circle they meet in, and every point of the axis they both hold.
/// [`coaxial`] refuses circles beside a point, `Undecided::OnAxis`, as [`SurfaceMeet`] carries one or the other; a caller that knows which part of
/// each surface it has can tell whether the point is any of its business.
pub fn coaxial_apart(a: &Revolution, b: &Revolution, tol: Tol) -> Result<(Vec<Circle3>, Vec<Vec3>), SsiRefusal> {
    let (o, w) = one_axis(a, b, tol)?;
    match meridians(o, w, a, b, tol)? {
        Some((rings, points)) => Ok((rings.into_iter().map(|p| ring(o, w, p)).collect(), points.into_iter().map(|t| o + w * t).collect())),
        None => Err(SsiRefusal::Undecided(Undecided::Tangent)),
    }
}

fn ring(o: Vec3, w: Vec3, p: Vec2) -> Circle3 {
    Circle3 { centre: o + w * p.x, normal: w, radius: p.y }
}

/// The meridian crossings of `a` and `b` about the axis through `o` along unit `w`, lifted to circles.
fn meridian_meet(o: Vec3, w: Vec3, a: &Revolution, b: &Revolution, tol: Tol) -> Result<SurfaceMeet, SsiRefusal> {
    let Some((rings, axis_pts)) = meridians(o, w, a, b, tol)? else { return Ok(SurfaceMeet::Coincident) };
    match (rings.is_empty(), axis_pts.len()) {
        (true, 0) => Ok(SurfaceMeet::Empty),
        (true, 1) => Ok(SurfaceMeet::Point(o + w * axis_pts[0])),
        (false, 0) => Ok(SurfaceMeet::Curves(rings.into_iter().map(|p| Conic::Circle(ring(o, w, p))).collect())),
        _ => Err(SsiRefusal::Undecided(Undecided::OnAxis)),
    }
}

/// Where the meridians cross, as (along the axis, from it): the crossings off the axis, and those on it by their place along it. `None` where the
/// meridians are one.
#[allow(clippy::type_complexity)]
fn meridians(o: Vec3, w: Vec3, a: &Revolution, b: &Revolution, tol: Tol) -> Result<Option<(Vec<Vec2>, Vec<f64>)>, SsiRefusal> {
    let (pa, pb) = (a.pieces(o, w)?, b.pieces(o, w)?);
    let mut hits: Vec<Vec2> = Vec::new();
    let tangent = |p: Vec2| -> Result<(), SsiRefusal> {
        if p.y >= -tol.lin { Err(SsiRefusal::Undecided(Undecided::Tangent)) } else { Ok(()) }
    };
    for x in pa.iter().flatten() {
        for y in pb.iter().flatten() {
            match (x, y) {
                (Piece::Line(l1), Piece::Line(l2)) => match line_line2(l1, l2, tol) {
                    LineLine2::Point { p, .. } => hits.push(p),
                    LineLine2::Parallel => {}
                    LineLine2::Coincident => return Ok(None),
                },
                (Piece::Line(l), Piece::Circle(k)) | (Piece::Circle(k), Piece::Line(l)) => match line_circle2(l, k, tol) {
                    LineCircle::Two(p, q) => hits.extend([p, q]),
                    LineCircle::Tangent(p) => tangent(p)?,
                    LineCircle::Miss => {}
                },
                (Piece::Circle(k1), Piece::Circle(k2)) => match circle_circle2(k1, k2, tol) {
                    CircleCircle::Two(p, q) => hits.extend([p, q]),
                    CircleCircle::Tangent(p) => tangent(p)?,
                    CircleCircle::Separate | CircleCircle::Contained => {}
                    CircleCircle::Coincident => return Ok(None),
                },
            }
        }
    }
    let mut rings: Vec<Vec2> = Vec::new();
    let mut axis_pts: Vec<f64> = Vec::new();
    for p in hits {
        if p.y > tol.lin {
            if !rings.iter().any(|q| q.dist(p) <= tol.lin) {
                rings.push(p);
            }
        } else if p.y >= -tol.lin && !axis_pts.iter().any(|t| libm::fabs(t - p.x) <= tol.lin) {
            axis_pts.push(p.x);
        }
    }
    rings.sort_by(|p, q| p.x.total_cmp(&q.x).then(p.y.total_cmp(&q.y)));
    Ok(Some((rings, axis_pts)))
}

// ---------------------------------------------------------------------------------------------------------------
// MESH-QUADRIC (LEDGER SR1522): a line against any surface of revolution, for brep_core's ray parity over cone, sphere
// and torus faces. The surface's implicit function along the line is a polynomial in the line's parameter (degree 1
// for a plane, 2 for a cylinder, a double cone or a sphere, 4 for a torus); degree <= 2 is solved in closed form, the
// torus by isolating its real roots between the real roots of its derivative (recursively, down to a line) and bisecting
// each sign change to the last bit. A touch is an extremum of the polynomial whose point lies within `tol.lin` of the
// surface (`Revolution::distance`); the crossings in the two intervals beside a touch are its own two and are not
// listed (line_cylinder's rule: a closest approach within the band is `Tangent`, never `Two`).
// ---------------------------------------------------------------------------------------------------------------

/// A line against a surface of revolution ([`line_revolution`]).
#[derive(Clone, Debug, PartialEq)]
pub enum LineRevolution {
    /// The line lies on the surface within `tol.lin` (a plane's line, a cylinder's ruling, a cone's generator).
    On,
    /// Every crossing and touch, ascending in the line's parameter: `(t, touch)`.
    Hits(Vec<(f64, bool)>),
}

/// Horner, coefficients ascending.
fn poly_at(c: &[f64], t: f64) -> f64 {
    c.iter().rev().fold(0.0, |acc, &k| acc * t + k)
}

/// The last bit of a sign change of `c` in [a, b] (fa, fb of opposite signs).
fn bisect(c: &[f64], mut a: f64, mut b: f64) -> f64 {
    let mut fa = poly_at(c, a);
    for _ in 0..200 {
        let m = 0.5 * (a + b);
        if m <= a || m >= b {
            break;
        }
        let fm = poly_at(c, m);
        if fm == 0.0 {
            return m;
        }
        if (fm < 0.0) == (fa < 0.0) {
            a = m;
            fa = fm;
        } else {
            b = m;
        }
    }
    0.5 * (a + b)
}

/// The real roots of `c` (ascending coefficients, an exact zero leading term trimmed) in [lo, hi], ascending: each
/// interval between consecutive real roots of the derivative is monotone, so it holds at most one root.
fn real_roots(c: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    let mut n = c.len();
    while n > 0 && c[n - 1] == 0.0 {
        n -= 1;
    }
    let c = &c[..n];
    if n <= 1 {
        return Vec::new();
    }
    if n == 2 {
        let t = -c[0] / c[1];
        return if t >= lo && t <= hi { vec![t] } else { Vec::new() };
    }
    let d: Vec<f64> = (1..n).map(|i| c[i] * i as f64).collect();
    let mut pts = vec![lo];
    pts.extend(real_roots(&d, lo, hi));
    pts.push(hi);
    let mut out: Vec<f64> = Vec::new();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (fa, fb) = (poly_at(c, a), poly_at(c, b));
        if fa == 0.0 {
            if out.last() != Some(&a) {
                out.push(a);
            }
        } else if fb != 0.0 && (fa < 0.0) != (fb < 0.0) {
            out.push(bisect(c, a, b));
        }
    }
    if poly_at(c, hi) == 0.0 && out.last() != Some(&hi) {
        out.push(hi);
    }
    out
}

/// The line `l` (unit `dir`) against `s` (see the section head). The cone is the DOUBLE cone (`Cone`'s own set): a
/// caller whose face lies on one nappe filters by its face.
pub fn line_revolution(l: &Line, s: &Revolution, tol: Tol) -> LineRevolution {
    let d = l.dir;
    // On: three points a long way apart all on the surface (a line meets a curved surface in at most four points).
    let far = 1e3 * (1.0 + l.point.magnitude());
    if [-far, 0.0, far].iter().all(|&t| s.distance(l.at(t)) <= tol.lin) {
        return LineRevolution::On;
    }
    let axis_poly = |o: Vec3, w: Vec3| {
        let q0 = l.point - o;
        let (a0, a1) = (q0.dot(w), d.dot(w));
        let (p0, p1) = (q0 - w * a0, d - w * a1);
        ([p0.mag_sq(), 2.0 * p0.dot(p1), p1.mag_sq()], a0, a1)
    };
    let (c, lo, hi): (Vec<f64>, f64, f64) = match *s {
        Revolution::Plane(pl) => (vec![pl.normal.dot(l.point) - pl.d, pl.normal.dot(d)], f64::NEG_INFINITY, f64::INFINITY),
        Revolution::Cylinder(cy) => {
            let (r, _, _) = axis_poly(cy.axis.point, cy.axis.dir);
            (vec![r[0] - cy.radius * cy.radius, r[1], r[2]], f64::NEG_INFINITY, f64::INFINITY)
        }
        Revolution::Cone(k) => {
            let (r, a0, a1) = axis_poly(k.apex, k.axis);
            let s2 = k.slope * k.slope;
            (vec![r[0] - s2 * a0 * a0, r[1] - 2.0 * s2 * a0 * a1, r[2] - s2 * a1 * a1], f64::NEG_INFINITY, f64::INFINITY)
        }
        Revolution::Sphere(sp) => {
            let q0 = l.point - sp.centre;
            let tc = -q0.dot(d);
            (vec![q0.mag_sq() - sp.radius * sp.radius, 2.0 * q0.dot(d), d.mag_sq()], tc - 2.0 * sp.radius - 1.0, tc + 2.0 * sp.radius + 1.0)
        }
        Revolution::Torus(tr) => {
            let (r, a0, a1) = axis_poly(tr.centre, tr.axis);
            let k = tr.major * tr.major - tr.minor * tr.minor;
            let sq = [r[0] + a0 * a0 + k, r[1] + 2.0 * a0 * a1, r[2] + a1 * a1];
            let m = 4.0 * tr.major * tr.major;
            let c = vec![
                sq[0] * sq[0] - m * r[0],
                2.0 * sq[0] * sq[1] - m * r[1],
                sq[1] * sq[1] + 2.0 * sq[0] * sq[2] - m * r[2],
                2.0 * sq[1] * sq[2],
                sq[2] * sq[2],
            ];
            let tc = -(l.point - tr.centre).dot(d);
            let b = 2.0 * (tr.major + tr.minor) + 1.0;
            (c, tc - b, tc + b)
        }
    };
    let touch = |t: f64| s.distance(l.at(t)) <= tol.lin;
    let mut hits: Vec<(f64, bool)> = Vec::new();
    if c.len() <= 3 {
        // Closed form: a line (plane), or a quadratic whose vertex is its one extremum.
        let (c0, c1, c2) = (c[0], c[1], if c.len() == 3 { c[2] } else { 0.0 });
        if c2 == 0.0 || libm::fabs(c2) <= 1e-15 * (libm::fabs(c1) + libm::fabs(c0)) {
            if c1 != 0.0 {
                hits.push((-c0 / c1, false));
            }
        } else {
            let tv = -c1 / (2.0 * c2);
            if touch(tv) {
                hits.push((tv, true));
            } else {
                let disc = c1 * c1 - 4.0 * c2 * c0;
                if disc > 0.0 {
                    let qq = -0.5 * (c1 + libm::sqrt(disc) * if c1 < 0.0 { -1.0 } else { 1.0 });
                    let (t0, t1) = (qq / c2, c0 / qq);
                    hits.push((t0.min(t1), false));
                    hits.push((t0.max(t1), false));
                }
            }
        }
        return LineRevolution::Hits(hits);
    }
    // The quartic: its extrema split the interval; a touching extremum stands for the two crossings beside it.
    let dc: Vec<f64> = (1..c.len()).map(|i| c[i] * i as f64).collect();
    let crit = real_roots(&dc, lo, hi);
    let touches: Vec<f64> = crit.iter().copied().filter(|&t| touch(t)).collect();
    let mut pts = vec![lo];
    pts.extend(crit.iter().copied());
    pts.push(hi);
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if touches.contains(&a) || touches.contains(&b) {
            continue;
        }
        let (fa, fb) = (poly_at(&c, a), poly_at(&c, b));
        if fa == 0.0 {
            hits.push((a, false));
        } else if fb != 0.0 && (fa < 0.0) != (fb < 0.0) {
            hits.push((bisect(&c, a, b), false));
        }
    }
    hits.extend(touches.iter().map(|&t| (t, true)));
    hits.sort_by(|x, y| x.0.total_cmp(&y.0));
    hits.dedup_by(|x, y| x.0 == y.0);
    LineRevolution::Hits(hits)
}
