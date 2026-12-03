//! CHARTER: Vug (CODEX §2, 3D) — shared-core: the quadric surface forms (cylinder, double cone, sphere) and the torus,
//! each in implicit, frame-free form (an axis, never a frame), with a closed-form distance; and the conic curves the
//! closed-form surface/surface intersections return (VUG-GEOM-QUADRIC, LEDGER SR1325). The intersections themselves
//! live in [`crate::intersect`]. Constructors refuse by [`Degenerate`]; nothing here panics.

use crate::prim::{Circle2, Circle3, Line, Line2, Plane};
use crate::tol::Degenerate;
use crate::vec::{Vec2, Vec3};

fn finite(ok: bool) -> Result<(), Degenerate> {
    if ok { Ok(()) } else { Err(Degenerate::NonFinite) }
}

fn positive(r: f64) -> Result<f64, Degenerate> {
    finite(r.is_finite())?;
    if r > 0.0 { Ok(r) } else { Err(Degenerate::ZeroRadius) }
}

/// The axial coordinate `t` and the distance `rho` from the axis of `p`, for the axis through `o` along unit `w`.
pub(crate) fn meridian(o: Vec3, w: Vec3, p: Vec3) -> (f64, f64) {
    let d = p - o;
    let t = d.dot(w);
    (t, (d - w * t).magnitude())
}

/// The infinite circular cylinder of `radius` about `axis`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cylinder {
    pub axis: Line,
    pub radius: f64,
}

impl Cylinder {
    /// Refuses a zero axis direction (`ZeroVector`), a radius that is not positive (`ZeroRadius`), a non-finite input.
    pub fn new(axis: Line, radius: f64) -> Result<Self, Degenerate> {
        Ok(Cylinder { axis: Line::new(axis.point, axis.dir)?, radius: positive(radius)? })
    }
    /// The distance from `p` to the surface.
    pub fn distance(&self, p: Vec3) -> f64 {
        libm::fabs(meridian(self.axis.point, self.axis.dir, p).1 - self.radius)
    }
}

/// The DOUBLE right circular cone: both nappes of the points whose angle to the axis line through `apex` (unit
/// direction `axis`) is `atan(slope)`. The quadric has both nappes, so every intersection here answers for both; a
/// caller whose face lies on one nappe filters by nappe (brep_core's cone face, `brep_core::surface::intersect`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    pub apex: Vec3,
    pub axis: Vec3,
    /// tan of the half-angle, > 0.
    pub slope: f64,
}

impl Cone {
    /// Refuses a non-finite apex or slope (`NonFinite`: an apex at infinity, i.e. a slope of zero, lands here), a zero
    /// axis (`ZeroVector`), a slope that is not positive (`ZeroRadius`: the cone has no opening).
    pub fn new(apex: Vec3, axis: Vec3, slope: f64) -> Result<Self, Degenerate> {
        finite(apex.is_finite())?;
        Ok(Cone { apex, axis: axis.normalize()?, slope: positive(slope)? })
    }
    /// The distance from `p` to the double cone: in the meridian half-plane (rho, t) the cone is the two generator
    /// rays from the apex at (slope, +1) and (slope, -1); the distance is to the nearer ray (to the apex itself when
    /// `p` projects behind both).
    pub fn distance(&self, p: Vec3) -> f64 {
        let (t, rho) = meridian(self.apex, self.axis, p);
        let n = libm::sqrt(1.0 + self.slope * self.slope);
        let ray = |s: f64| {
            let (gx, gy) = (self.slope / n, s / n);
            if rho * gx + t * gy <= 0.0 { libm::hypot(rho, t) } else { libm::fabs(rho * gy - t * gx) }
        };
        ray(1.0).min(ray(-1.0))
    }
}

/// The sphere of `radius` about `centre`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sphere {
    pub centre: Vec3,
    pub radius: f64,
}

impl Sphere {
    pub fn new(centre: Vec3, radius: f64) -> Result<Self, Degenerate> {
        finite(centre.is_finite())?;
        Ok(Sphere { centre, radius: positive(radius)? })
    }
    pub fn distance(&self, p: Vec3) -> f64 {
        libm::fabs(p.dist(self.centre) - self.radius)
    }
}

/// The torus about the axis through `centre` along unit `axis`: the circle of radius `minor` whose centre is at
/// distance `major` from the axis, swept about it. As a set its meridian is the two circles at rho = +-major, so a
/// spindle torus (major <= minor) is answered as the set it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Torus {
    pub centre: Vec3,
    pub axis: Vec3,
    pub major: f64,
    pub minor: f64,
}

impl Torus {
    pub fn new(centre: Vec3, axis: Vec3, major: f64, minor: f64) -> Result<Self, Degenerate> {
        finite(centre.is_finite())?;
        Ok(Torus { centre, axis: axis.normalize()?, major: positive(major)?, minor: positive(minor)? })
    }
    /// The distance to the nearer of the two meridian circles.
    pub fn distance(&self, p: Vec3) -> f64 {
        let (t, rho) = meridian(self.centre, self.axis, p);
        let d1 = libm::fabs(libm::hypot(rho - self.major, t) - self.minor);
        let d2 = libm::fabs(libm::hypot(rho + self.major, t) - self.minor);
        d1.min(d2)
    }
}

/// An ellipse in space: `centre + major a cos t + (normal x major) b sin t`, `major` and `normal` unit and
/// perpendicular, `a >= b > 0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ellipse3 {
    pub centre: Vec3,
    pub normal: Vec3,
    pub major: Vec3,
    pub a: f64,
    pub b: f64,
}

impl Ellipse3 {
    pub fn point(&self, t: f64) -> Vec3 {
        self.centre + self.major * (self.a * libm::cos(t)) + self.normal.cross(self.major) * (self.b * libm::sin(t))
    }
}

/// A parabola in space: `vertex + axis t^2 / (4 focal) + (normal x axis) t`, `axis` the unit opening direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parabola3 {
    pub vertex: Vec3,
    pub normal: Vec3,
    pub axis: Vec3,
    pub focal: f64,
}

impl Parabola3 {
    pub fn point(&self, t: f64) -> Vec3 {
        self.vertex + self.axis * (t * t / (4.0 * self.focal)) + self.normal.cross(self.axis) * t
    }
}

/// ONE branch of a hyperbola, the one toward `+major`: `centre + major a cosh t + (normal x major) b sinh t`. A
/// section with both branches is two values, the second with `major` negated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hyperbola3 {
    pub centre: Vec3,
    pub normal: Vec3,
    pub major: Vec3,
    pub a: f64,
    pub b: f64,
}

impl Hyperbola3 {
    pub fn point(&self, t: f64) -> Vec3 {
        self.centre + self.major * (self.a * libm::cosh(t)) + self.normal.cross(self.major) * (self.b * libm::sinh(t))
    }
}

/// A curve a closed-form surface/surface intersection returns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Conic {
    Line(Line),
    Circle(Circle3),
    Ellipse(Ellipse3),
    Parabola(Parabola3),
    Hyperbola(Hyperbola3),
}

impl Conic {
    /// The point at parameter `t` (a line's `t` in millimetres; a circle's and an ellipse's an angle; a parabola's
    /// the coordinate across its axis; a hyperbola's the hyperbolic angle).
    pub fn point(&self, t: f64) -> Vec3 {
        match self {
            Conic::Line(l) => l.at(t),
            Conic::Circle(c) => c.point_at(t),
            Conic::Ellipse(e) => e.point(t),
            Conic::Parabola(p) => p.point(t),
            Conic::Hyperbola(h) => h.point(t),
        }
    }
}

/// A surface of revolution about an axis, for the coaxial road ([`crate::intersect::coaxial`]): a plane counts when its
/// normal lies on the axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Revolution {
    Plane(Plane),
    Cylinder(Cylinder),
    Cone(Cone),
    Sphere(Sphere),
    Torus(Torus),
}

/// One meridian piece in the full (t, rho) plane of an axis.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Piece {
    Line(Line2),
    Circle(Circle2),
}

impl Revolution {
    /// The axis this surface carries (a point on it and its unit direction); `None` for a sphere and a plane.
    pub(crate) fn axis(&self) -> Option<(Vec3, Vec3)> {
        match self {
            Revolution::Cylinder(c) => Some((c.axis.point, c.axis.dir)),
            Revolution::Cone(c) => Some((c.apex, c.axis)),
            Revolution::Torus(t) => Some((t.centre, t.axis)),
            Revolution::Plane(_) | Revolution::Sphere(_) => None,
        }
    }

    /// The distance from `p` to the surface.
    pub fn distance(&self, p: Vec3) -> f64 {
        match self {
            Revolution::Plane(pl) => libm::fabs(pl.signed_distance(p)),
            Revolution::Cylinder(c) => c.distance(p),
            Revolution::Cone(c) => c.distance(p),
            Revolution::Sphere(s) => s.distance(p),
            Revolution::Torus(t) => t.distance(p),
        }
    }

    /// Whether this surface is a surface of revolution about the axis through `o` along unit `w`: the axis
    /// direction within `ang` (a plane's normal on the axis), the axis point within `lin` of the line.
    pub(crate) fn about(&self, o: Vec3, w: Vec3, lin: f64, ang: f64) -> bool {
        let on = |p: Vec3| meridian(o, w, p).1 <= lin;
        let par = |v: Vec3| w.cross(v).magnitude() <= ang;
        match self {
            Revolution::Plane(pl) => par(pl.normal),
            Revolution::Cylinder(c) => par(c.axis.dir) && on(c.axis.point),
            Revolution::Cone(c) => par(c.axis) && on(c.apex),
            Revolution::Sphere(s) => on(s.centre),
            Revolution::Torus(t) => par(t.axis) && on(t.centre),
        }
    }

    /// The meridian pieces in the full (t, rho) plane of the axis through `o` along unit `w`, the mirror rho -> -rho
    /// included, so the set of pieces is symmetric and a crossing at rho > 0 is a circle of the surface.
    pub(crate) fn pieces(&self, o: Vec3, w: Vec3) -> Result<[Option<Piece>; 2], Degenerate> {
        let t_of = |p: Vec3| (p - o).dot(w);
        let line = |t: f64, rho: f64, dt: f64, dr: f64| -> Result<Option<Piece>, Degenerate> {
            Ok(Some(Piece::Line(Line2::new(Vec2::new(t, rho), Vec2::new(dt, dr))?)))
        };
        let circle = |t: f64, rho: f64, r: f64| -> Result<Option<Piece>, Degenerate> {
            Ok(Some(Piece::Circle(Circle2::new(Vec2::new(t, rho), r)?)))
        };
        Ok(match self {
            Revolution::Plane(pl) => {
                // n . (o + w t) = d along the axis.
                let tp = (pl.d - pl.normal.dot(o)) / pl.normal.dot(w);
                [line(tp, 0.0, 0.0, 1.0)?, None]
            }
            Revolution::Cylinder(c) => [line(0.0, c.radius, 1.0, 0.0)?, line(0.0, -c.radius, 1.0, 0.0)?],
            Revolution::Cone(c) => {
                let ta = t_of(c.apex);
                [line(ta, 0.0, 1.0, c.slope)?, line(ta, 0.0, 1.0, -c.slope)?]
            }
            Revolution::Sphere(s) => [circle(t_of(s.centre), 0.0, s.radius)?, None],
            Revolution::Torus(t) => {
                let tc = t_of(t.centre);
                [circle(tc, t.major, t.minor)?, circle(tc, -t.major, t.minor)?]
            }
        })
    }
}
