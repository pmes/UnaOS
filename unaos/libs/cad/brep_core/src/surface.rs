//! The analytic surfaces, each written in a `Frame` with its own (u, v) parametrization, and the closed-form
//! surface/surface intersections. u is the angle about f.z on every surface of revolution.
//!
//! - Plane    S = o + u x + v y                                  (normal z)
//! - Cylinder S = o + r e(u) + v z                                (e(u) = x cos u + y sin u)
//! - Cone     S = o + (r0 + k v) e(u) + v z                       (k = dr/dv; the apex where r0 + k v = 0)
//! - Sphere   S = o + r (cos v e(u) + sin v z)                    (v the latitude in [-π/2, π/2])
//! - Torus    S = o + (R + r cos v) e(u) + r sin v z
//!
//! On each, S_u × S_v points away from the axis (outward for a solid of revolution with ρ > 0); a face whose material
//! lies the other way sets `Face::reversed`.

use crate::Refusal;
use crate::conecyl;
use crate::conic::ConeFlat;
use crate::torcut::{self, Cutter};
use crate::curve::{Curve, Frame};
use crate::cylcyl::{CylCyl, MIN_WALL_RATIO, THIN_WALL};
use geom_core::{
    Circle2, CircleCircle, Conic, Line, Plane, PlanePlane, Revolution, SsiRefusal, SurfaceMeet, Tol, Vec2, Vec3,
    circle_circle2, coaxial, plane_cone, plane_cylinder, plane_plane, plane_sphere, plane_torus, sphere_sphere,
};
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Torus,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    Plane { f: Frame },
    Cylinder { f: Frame, r: f64 },
    Cone { f: Frame, r0: f64, k: f64 },
    Sphere { f: Frame, r: f64 },
    Torus { f: Frame, major: f64, minor: f64 },
}

fn e(f: &Frame, u: f64) -> Vec3 {
    f.x * libm::cos(u) + f.y * libm::sin(u)
}
fn e_du(f: &Frame, u: f64) -> Vec3 {
    f.y * libm::cos(u) - f.x * libm::sin(u)
}

impl Surface {
    pub fn kind(&self) -> SurfaceKind {
        match self {
            Surface::Plane { .. } => SurfaceKind::Plane,
            Surface::Cylinder { .. } => SurfaceKind::Cylinder,
            Surface::Cone { .. } => SurfaceKind::Cone,
            Surface::Sphere { .. } => SurfaceKind::Sphere,
            Surface::Torus { .. } => SurfaceKind::Torus,
        }
    }

    pub fn frame(&self) -> &Frame {
        match self {
            Surface::Plane { f }
            | Surface::Cylinder { f, .. }
            | Surface::Cone { f, .. }
            | Surface::Sphere { f, .. }
            | Surface::Torus { f, .. } => f,
        }
    }

    pub fn point(&self, u: f64, v: f64) -> Vec3 {
        match self {
            Surface::Plane { f } => f.o + f.x * u + f.y * v,
            Surface::Cylinder { f, r } => f.o + e(f, u) * *r + f.z * v,
            Surface::Cone { f, r0, k } => f.o + e(f, u) * (*r0 + *k * v) + f.z * v,
            Surface::Sphere { f, r } => f.o + (e(f, u) * libm::cos(v) + f.z * libm::sin(v)) * *r,
            Surface::Torus { f, major, minor } => {
                f.o + e(f, u) * (*major + *minor * libm::cos(v)) + f.z * (*minor * libm::sin(v))
            }
        }
    }

    /// ∂S/∂u.
    pub fn du(&self, u: f64, v: f64) -> Vec3 {
        match self {
            Surface::Plane { f } => f.x,
            Surface::Cylinder { f, r } => e_du(f, u) * *r,
            Surface::Cone { f, r0, k } => e_du(f, u) * (*r0 + *k * v),
            Surface::Sphere { f, r } => e_du(f, u) * (*r * libm::cos(v)),
            Surface::Torus { f, major, minor } => e_du(f, u) * (*major + *minor * libm::cos(v)),
        }
    }

    /// ∂S/∂v.
    pub fn dv(&self, u: f64, v: f64) -> Vec3 {
        match self {
            Surface::Plane { f } => f.y,
            Surface::Cylinder { f, .. } => f.z,
            Surface::Cone { f, k, .. } => e(f, u) * *k + f.z,
            Surface::Sphere { f, r } => (f.z * libm::cos(v) - e(f, u) * libm::sin(v)) * *r,
            Surface::Torus { f, minor, .. } => (f.z * libm::cos(v) - e(f, u) * libm::sin(v)) * *minor,
        }
    }

    /// The unit normal S_u × S_v / |S_u × S_v|; refused at a singular point (a pole, an apex).
    pub fn normal(&self, u: f64, v: f64) -> Result<Vec3, Refusal> {
        if let Surface::Plane { f } = self {
            return Ok(f.z);
        }
        Ok(self.du(u, v).cross(self.dv(u, v)).normalize()?)
    }

    /// The distance from `p` to the surface, in closed form per kind (the cone's is the meridian distance to its
    /// generator line, exact on the nappe the faces use).
    pub fn distance(&self, p: Vec3) -> f64 {
        let (a, b, c) = self.frame().local(p);
        let rho = libm::hypot(a, b);
        match self {
            Surface::Plane { .. } => libm::fabs(c),
            Surface::Cylinder { r, .. } => libm::fabs(rho - *r),
            Surface::Cone { r0, k, .. } => libm::fabs(rho - (*r0 + *k * c)) / libm::sqrt(1.0 + *k * *k),
            Surface::Sphere { r, .. } => libm::fabs(libm::sqrt(a * a + b * b + c * c) - *r),
            Surface::Torus { major, minor, .. } => libm::fabs(libm::hypot(rho - *major, c) - *minor),
        }
    }
}

impl Surface {
    /// MESH-QUADRIC (LEDGER SR1522): the (u, v) of a point ON the surface, unwrapped: u = atan2 in (-π, π] on every
    /// surface of revolution (the plane's own (u, v) for a plane), v the cylinder's and cone's axial coordinate, the
    /// sphere's latitude, the torus's angle about the tube (atan2, in (-π, π]). The caller wraps both into its face's
    /// uv box. Each is the inverse of [`Surface::point`] on the surface.
    pub fn uv_raw(&self, p: Vec3) -> (f64, f64) {
        let (a, b, c) = self.frame().local(p);
        match self {
            Surface::Plane { .. } => (a, b),
            Surface::Cylinder { .. } | Surface::Cone { .. } => (libm::atan2(b, a), c),
            Surface::Sphere { .. } => (libm::atan2(b, a), libm::atan2(c, libm::hypot(a, b))),
            Surface::Torus { major, .. } => (libm::atan2(b, a), libm::atan2(c, libm::hypot(a, b) - *major)),
        }
    }

    /// MESH-QUADRIC (LEDGER SR1522): this surface as geom_core's [`Revolution`] (the cone as its double cone, apex at
    /// v = -r0 / k), for geom_core's `line_revolution`. `None` for a cone of zero slope (a cylinder written as a cone).
    pub fn revolution(&self) -> Option<Revolution> {
        let rev = match *self {
            Surface::Plane { f } => Revolution::Plane(Plane::from_point_normal(f.o, f.z).ok()?),
            Surface::Cylinder { f, r } => Revolution::Cylinder(geom_core::Cylinder::new(Line::new(f.o, f.z).ok()?, r).ok()?),
            Surface::Cone { f, r0, k } => {
                if k == 0.0 {
                    return None;
                }
                Revolution::Cone(geom_core::Cone::new(f.o - f.z * (r0 / k), f.z, libm::fabs(k)).ok()?)
            }
            Surface::Sphere { f, r } => Revolution::Sphere(geom_core::Sphere::new(f.o, r).ok()?),
            Surface::Torus { f, major, minor } => Revolution::Torus(geom_core::Torus::new(f.o, f.z, major, minor).ok()?),
        };
        Some(rev)
    }
}

/// The outcome of a surface/surface intersection.
#[derive(Clone, Debug, PartialEq)]
pub enum Intersection {
    Empty,
    Point(Vec3),
    Coincident,
    Curves(Vec<Curve>),
}

fn rank(k: SurfaceKind) -> u8 {
    match k {
        SurfaceKind::Plane => 0,
        SurfaceKind::Cylinder => 1,
        SurfaceKind::Sphere => 2,
        SurfaceKind::Cone => 3,
        SurfaceKind::Torus => 4,
    }
}

/// The closed-form intersection of two analytic surfaces (as unbounded surfaces), through geom_core's one table
/// (VUGQUADRIC, LEDGER SR1325): plane / plane (`plane_plane`), plane / cylinder (circle, zero / one / two lines, or an
/// ellipse), plane / sphere (circle, point, empty), cylinder / cylinder with parallel axes (`circle_circle2` in the
/// cross-section) or crossing (CUT-CROSS SR1562: cylcyl.rs's two branches while the smaller passes whole
/// through the larger), plane / cone (`plane_cone`: circle, ellipse, the apex, two lines through it), plane / torus with the
/// normal on the axis (`plane_torus`: circles), sphere / sphere (`sphere_sphere`: the radical circle) and every coaxial
/// pair of cylinder, cone, sphere and torus (`coaxial`: circles, or the shared apex). A cone face lies on ONE nappe
/// (radius r0 + k v >= 0, where `distance` is exact), geom_core's cone is the double cone: a closed curve on the other
/// nappe is dropped here (a plane past the apex is `Empty`; of a hyperbola the far branch), lines through the apex
/// are kept whole. CUT-CONE (SR1627): every other flat's section of a cone, ellipse, parabola or hyperbola, is one curve kind
/// (`Curve::Conic`, conic.rs), its parameter the angle about the cone's axis. CUT-TORUS (SR1720): so is every other flat's, and a parallel
/// round cut's, section of a torus (`Curve::Torus`, torcut.rs), and SPOKE (SR1755) a round cut's square to it (`Curve::Spoke`, spoke.rs). A tangent contact, or a contact on the common axis beside circles, refuses
/// `Undecided { a, b, why }`. Every other pair or configuration (a cylinder breaking out through another's side, equal radii crossing, a cylinder at a slant to a torus, other non-coaxial
/// pairs) is `NotClosedForm` by name (VUG-BREP-SSI owed, marching).
pub fn intersect(a: &Surface, b: &Surface, tol: Tol) -> Result<Intersection, Refusal> {
    let (a, b) = if rank(a.kind()) <= rank(b.kind()) { (a, b) } else { (b, a) };
    let (ka, kb) = (a.kind(), b.kind());
    let refuse = |r: SsiRefusal| match r {
        SsiRefusal::NotClosedForm => Refusal::NotClosedForm { a: ka, b: kb },
        SsiRefusal::Degenerate(d) => Refusal::Degenerate(d),
        SsiRefusal::Undecided(why) => Refusal::Undecided { a: ka, b: kb, why },
    };
    match (a, b) {
        (Surface::Plane { f: p }, Surface::Plane { f: q }) => {
            let pa = Plane::from_point_normal(p.o, p.z)?;
            let pb = Plane::from_point_normal(q.o, q.z)?;
            Ok(match plane_plane(&pa, &pb, tol) {
                PlanePlane::Line(l) => Intersection::Curves(vec![Curve::Line { o: l.point, dir: l.dir }]),
                PlanePlane::Parallel => Intersection::Empty,
                PlanePlane::Coincident => Intersection::Coincident,
            })
        }
        (Surface::Plane { f: p }, Surface::Cylinder { f: c, r }) => {
            let cyl = geom_core::Cylinder { axis: Line { point: c.o, dir: c.z }, radius: *r };
            lift(plane_cylinder(&plane_of(p), &cyl, tol)?, c, a, b)
        }
        (Surface::Plane { f: p }, Surface::Sphere { f: s, r }) => {
            lift(plane_sphere(&plane_of(p), &geom_core::Sphere { centre: s.o, radius: *r }, tol), p, a, b)
        }
        (Surface::Plane { f: p }, Surface::Cone { f, r0, k }) => {
            let m = plane_cone(&plane_of(p), &cone_of(b)?, tol).map_err(refuse)?;
            // geom_core settles the kind; an oblique one is written as the cone's own section (conic.rs).
            if matches!(&m, SurfaceMeet::Curves(cs) if cs.iter().any(|c| matches!(c, Conic::Ellipse(_) | Conic::Parabola(_) | Conic::Hyperbola(_)))) {
                let c = ConeFlat { f: *f, r0: *r0, k: *k, p: *p };
                return Ok(if c.exists() { Intersection::Curves(vec![Curve::Conic(Box::new(c))]) } else { Intersection::Empty });
            }
            lift(m, p, a, b)
        }
        (Surface::Plane { f: p }, Surface::Torus { f: t, major, minor }) => {
            // CUT-TORUS (SR1720): any flat not square to the axis.
            if p.z.cross(t.z).mag() > tol.ang {
                let cs = torcut::sections(t, *major, *minor, Cutter::Flat(*p), tol)?;
                return Ok(if cs.is_empty() { Intersection::Empty } else { Intersection::Curves(cs) });
            }
            let tor = geom_core::Torus::new(t.o, t.z, *major, *minor)?;
            lift(plane_torus(&plane_of(p), &tor, tol).map_err(refuse)?, p, a, b)
        }
        (Surface::Cylinder { f: c1, r: r1 }, Surface::Cylinder { f: c2, r: r2 }) => {
            if c1.z.cross(c2.z).mag() > tol.ang {
                return cross_cylinders(c1, *r1, c2, *r2, tol);
            }
            let (x, y, _) = c1.local(c2.o);
            // VUGBREPSWAP (SR492): geom_core's circle_circle2 takes the circles as built; `Circle2::new` keeps a zero radius refused.
            let k1 = Circle2::new(Vec2::new(0.0, 0.0), *r1)?;
            let k2 = Circle2::new(Vec2::new(x, y), *r2)?;
            let line = |q: Vec2| Curve::Line { o: c1.at(q.x, q.y, 0.0), dir: c1.z };
            Ok(match circle_circle2(&k1, &k2, tol) {
                CircleCircle::Two(p, q) => Intersection::Curves(vec![line(p), line(q)]),
                CircleCircle::Tangent(p) => Intersection::Curves(vec![line(p)]),
                CircleCircle::Separate | CircleCircle::Contained => Intersection::Empty,
                CircleCircle::Coincident => Intersection::Coincident,
            })
        }
        (Surface::Sphere { f: s1, r: r1 }, Surface::Sphere { f: s2, r: r2 }) => {
            let (g1, g2) = (geom_core::Sphere::new(s1.o, *r1)?, geom_core::Sphere::new(s2.o, *r2)?);
            lift(sphere_sphere(&g1, &g2, tol).map_err(refuse)?, s1, a, b)
        }
        // CONE-CYL (SR1665): a cylinder and a cone that share no axis.
        (Surface::Cylinder { f: c, r }, Surface::Cone { f, r0, k }) if !one_axis(c, f, tol) => Ok(Intersection::Curves(conecyl::sections(c, *r, f, *r0, *k, tol)?)),
        (Surface::Cone { f, r0, k }, Surface::Cone { f: g, r0: s0, k: l }) if !one_axis(f, g, tol) => side_by_side(f, *r0, *k, g, *s0, *l, tol),
        // CUT-TORUS (SR1720): a cylinder beside a torus's axis and parallel to it.
        (Surface::Cylinder { f: c, r }, Surface::Torus { f: t, major, minor }) if c.z.cross(t.z).mag() <= tol.ang && !one_axis(c, t, tol) => {
            let cs = torcut::sections(t, *major, *minor, Cutter::Round(*c, *r), tol)?;
            Ok(if cs.is_empty() { Intersection::Empty } else { Intersection::Curves(cs) })
        }
        // BALL-FACE-POLE (SR1933): a cylinder beside a ball's middle, parallel to the line the ball was turned about. How nearly parallel: over the ball's own
        // radius the two lines part by a thousandth of the tolerance at most ([`EVEN`]), or the edge would stand off the curve by many times that where the
        // two meet at a shallow angle.
        (Surface::Cylinder { f: c, r }, Surface::Sphere { f: s, r: big }) if c.z.cross(s.z).mag() * big <= EVEN * tol.lin && !through(c, s, tol) => {
            // So near the middle that the edge's height all but stands still: no touch, as the ring's words would have it.
            let (x, y, _) = c.local(s.o);
            let cs = torcut::sections(s, 0.0, *big, Cutter::Round(*c, *r), tol).map_err(|e| match e {
                Refusal::Undecided { .. } if libm::hypot(x, y) < 0.5 * libm::fabs(big - r) => Refusal::Unsupported(NEARLY_MIDDLE),
                e => e,
            })?;
            Ok(if cs.is_empty() { Intersection::Empty } else { Intersection::Curves(cs) })
        }
        // SPOKE (SR1755): a cylinder square to a torus's axis, both sides of the tube (bool/near.rs `meet_of` asks only for the side a face has).
        (Surface::Cylinder { .. }, Surface::Torus { .. }) if crate::spoke::square_cuts(a, b, [false; 2], tol).is_some() => {
            let cs = crate::spoke::square_cuts(a, b, [true; 2], tol).unwrap_or(Ok(Vec::new()))?;
            Ok(if cs.is_empty() { Intersection::Empty } else { Intersection::Curves(cs) })
        }
        // Every remaining pair has no plane: cylinder, cone, sphere, torus, two at a time, about one axis.
        _ => {
            let meet = lift(coaxial(&revolution(a)?, &revolution(b)?, tol).map_err(refuse)?, a.frame(), a, b)?;
            if let Intersection::Curves(cs) = &meet {
                through_middle(a, b, &cs.iter().map(|c| c.point(0.0)).collect::<Vec<_>>(), tol)?;
            }
            Ok(meet)
        }
    }
}

/// CUT-CROSS (SR1562): two cylinders whose axes are not parallel, d apart. The smaller one passing whole through the
/// larger (r + d < R) meets it in the two branches of cylcyl.rs; apart (d >= R + r) they do not meet; of one radius and with axes that meet
/// they cross in two ellipses ([`equal_rounds`], SR1816); every other pair between is not built and refuses `NotClosedForm` as before.
fn cross_cylinders(c1: &Frame, r1: f64, c2: &Frame, r2: f64, tol: Tol) -> Result<Intersection, Refusal> {
    let (f, r, g, big) = if r1 <= r2 { (c1, r1, c2, r2) } else { (c2, r2, c1, r1) };
    let c = CylCyl { f: *f, r, g: *g, big, far: false };
    let d = libm::fabs(c.offset());
    if d >= big + r + tol.lin {
        return Ok(Intersection::Empty);
    }
    if big - r <= EVEN * tol.lin && d <= EVEN * tol.lin {
        return equal_rounds(c1, c2, (r + big) * 0.5);
    }
    if big - r <= tol.lin && d <= tol.lin {
        return Err(Refusal::Unsupported(NEARLY_EVEN));
    }
    let wall = big - r - d;
    if wall <= tol.lin {
        return Err(Refusal::NotClosedForm { a: SurfaceKind::Cylinder, b: SurfaceKind::Cylinder });
    }
    if wall < MIN_WALL_RATIO * big {
        return Err(Refusal::Unsupported(THIN_WALL));
    }
    Ok(Intersection::Curves(vec![Curve::CylCyl(Box::new(c)), Curve::CylCyl(Box::new(CylCyl { far: true, ..c }))]))
}

/// EQUAL-ROUNDS (LEDGER SR1816): how nearly of one width, and how nearly meeting, two rounds are to be cut as [`equal_rounds`], as a part of Tol.lin.
/// Not the whole of it: axes that miss by d leave the ellipse by d r / s at a distance s from the points where the rounds touch, so at d = Tol.lin a
/// seam a third of the radius away already runs three times Tol past it. Drawn on one axis they miss by rounding, a ten-thousandth of this.
pub(crate) const EVEN: f64 = 1e-3;

/// EQUAL-ROUNDS (SR1816): what two rounds between that and the tolerance say.
pub const NEARLY_EVEN: &str = "two rounds that cross there are of nearly one width, or their axes nearly meet, and not quite: make them the same width and \
                               let their axes meet, or make one clearly narrower";

/// EQUAL-ROUNDS (LEDGER SR1816): two cylinders of one radius whose axes, along a and b, meet: a point as far from one as from the other lies in the
/// flat through the meeting square to a - b or in the one square to a + b, so they meet in those two flats' ellipses. Both are r wide along a x b,
/// and cross there, at parameters -+ pi / 2, where the two rounds touch: bool/mod.rs makes those two points vertices.
fn equal_rounds(c1: &Frame, c2: &Frame, r: f64) -> Result<Intersection, Refusal> {
    let (a, b, w) = (c1.z, c2.z, c2.o - c1.o);
    // The axes' nearest points, and half way between them.
    let k = a.dot(b);
    let (s, t) = ((w.dot(a) - k * w.dot(b)) / (1.0 - k * k), (k * w.dot(a) - w.dot(b)) / (1.0 - k * k));
    let c = (c1.o + a * s + c2.o + b * t) * 0.5;
    let across = a.cross(b);
    let mut out = Vec::new();
    for long in [a + b, a - b] {
        let f = Frame::new(c, long.cross(across), long)?;
        out.push(Curve::Ellipse { f, a: r / f.x.cross(a).mag(), b: r });
    }
    Ok(Intersection::Curves(out))
}

/// CUT-BALL-FACE (LEDGER SR1930): what a round face says whose line passes near a ball's middle and not through it.
pub const NEARLY_MIDDLE: &str = "a round or tapered face there runs nearly through the middle of a ball and not quite, so that its edge is not quite a circle: \
                                 let its line run through the ball's middle";

/// CUT-BALL-FACE (LEDGER SR1930): a round face about a line that passes a ball's middle by d meets it in a circle only at d = 0. Else each point of the
/// edge stands as much as d / s from that circle, s the sine between the two faces there: so d within Tol is not enough where they meet at a
/// shallow angle, and the edge itself is asked to keep to a thousandth of the tolerance, as [`EVEN`] has it. Drawn through the middle, d is rounding.
/// `at`: a point of each circle.
pub(crate) fn through_middle(a: &Surface, b: &Surface, at: &[Vec3], tol: Tol) -> Result<(), Refusal> {
    let (ball, other) = match (a, b) {
        (Surface::Sphere { f, .. }, o) | (o, Surface::Sphere { f, .. }) => (f, o),
        _ => return Ok(()),
    };
    let (x, y, _) = other.frame().local(ball.o);
    let d = libm::hypot(x, y);
    for &p in at {
        let (u, v) = other.uv_raw(p);
        // The ball's own normal there: read so, it stands at the ball's poles too.
        if d > EVEN * tol.lin * other.normal(u, v)?.cross((p - ball.o).normalize()?).mag() {
            return Err(Refusal::Unsupported(NEARLY_MIDDLE));
        }
    }
    Ok(())
}

/// Whether a cylinder's line runs through a ball's middle, to the tolerance: then [`coaxial`] answers, and [`through_middle`] judges how nearly.
fn through(c: &Frame, ball: &Frame, tol: Tol) -> bool {
    let (x, y, _) = c.local(ball.o);
    libm::hypot(x, y) <= tol.lin
}

/// Whether two frames' axes are one line.
fn one_axis(a: &Frame, b: &Frame, tol: Tol) -> bool {
    let (x, y, _) = a.local(b.o);
    a.z.cross(b.z).mag() <= tol.ang && libm::hypot(x, y) <= tol.lin
}

/// CONE-CYL (SR1665): two cones of one slope, side by side, facing one way. With d the way from one axis to the other, rho1^2 - rho2^2 is
/// linear across them and (r1 + k v)^2 - (r2 + k v)^2 linear along them, so what both hold lies in one flat: its section of either.
fn side_by_side(f: &Frame, r1: f64, k: f64, g: &Frame, s0: f64, l: f64, tol: Tol) -> Result<Intersection, Refusal> {
    let l = l * f.z.dot(g.z).signum();
    if f.z.cross(g.z).mag() > tol.ang || libm::fabs(k - l) > 1e-12 * libm::fabs(k) {
        return Err(Refusal::Unsupported(conecyl::TWO_SLOPES));
    }
    let (x, y, v) = f.local(g.o);
    let r2 = s0 - k * v; // the other's radius at this one's v = 0
    let n = f.x * (2.0 * x) + f.y * (2.0 * y) - f.z * (2.0 * k * (r1 - r2));
    let at = x * x + y * y + (r1 - r2) * (r1 + r2);
    let hint = if libm::fabs(n.dot(f.z)) < 0.9 * n.mag() { f.z } else { f.x };
    let c = ConeFlat { f: *f, r0: r1, k, p: Frame::new(f.o + n * (at / n.dot(n)), n, hint)? };
    Ok(if c.exists() { Intersection::Curves(vec![Curve::Conic(Box::new(c))]) } else { Intersection::Empty })
}

/// A plane face's frame as geom_core's `n . X = d`.
fn plane_of(p: &Frame) -> Plane {
    Plane { normal: p.z, d: p.z.dot(p.o) }
}

/// A brep cone as geom_core's double cone: the apex where r0 + k v = 0, slope |k| (k = 0 puts the apex at infinity and
/// refuses `Degenerate(NonFinite)`).
fn cone_of(s: &Surface) -> Result<geom_core::Cone, Refusal> {
    let Surface::Cone { f, r0, k } = s else { return Err(Refusal::BadParam("cone expected")) };
    Ok(geom_core::Cone::new(f.o - f.z * (*r0 / *k), f.z, libm::fabs(*k))?)
}

/// A brep surface other than a plane as geom_core's surface of revolution.
fn revolution(s: &Surface) -> Result<Revolution, Refusal> {
    Ok(match s {
        Surface::Plane { f } => Revolution::Plane(plane_of(f)),
        Surface::Cylinder { f, r } => Revolution::Cylinder(geom_core::Cylinder::new(Line { point: f.o, dir: f.z }, *r)?),
        Surface::Cone { .. } => Revolution::Cone(cone_of(s)?),
        Surface::Sphere { f, r } => Revolution::Sphere(geom_core::Sphere::new(f.o, *r)?),
        Surface::Torus { f, major, minor } => Revolution::Torus(geom_core::Torus::new(f.o, f.z, *major, *minor)?),
    })
}

/// HALF-ROUND-FOOT (LEDGER SR1815): what two surfaces about one axis meet in where [`intersect`] says `Undecided::OnAxis`: their circles, and the points of
/// the axis both hold, for the caller to ask its two faces about.
pub(crate) fn circles_and_points(a: &Surface, b: &Surface, tol: Tol) -> Result<(Vec<Curve>, Vec<Vec3>), Refusal> {
    let undecided = |_| Refusal::Undecided { a: a.kind(), b: b.kind(), why: geom_core::Undecided::OnAxis };
    let (rings, points) = geom_core::coaxial_apart(&revolution(a)?, &revolution(b)?, tol).map_err(undecided)?;
    let hint = if a.kind() == SurfaceKind::Plane { b.frame() } else { a.frame() };
    let Intersection::Curves(cs) = lift(SurfaceMeet::Curves(rings.into_iter().map(Conic::Circle).collect()), hint, a, b)? else { return Ok((Vec::new(), points)) };
    Ok((cs, points))
}

/// Whether `p` lies on the nappe a brep surface's faces use (only a cone has two: radius r0 + k v >= 0).
fn on_face_nappe(s: &Surface, p: Vec3) -> bool {
    match s {
        Surface::Cone { f, r0, k } => *r0 + *k * f.local(p).2 >= 0.0,
        _ => true,
    }
}

/// geom_core's answer as brep curves. A circle's frame takes `hint`'s x axis (its y when x lies along the circle's
/// normal) as its parameter origin; an ellipse's its major axis. A closed curve on a cone's other nappe is dropped.
fn lift(m: SurfaceMeet, hint: &Frame, a: &Surface, b: &Surface) -> Result<Intersection, Refusal> {
    let cs = match m {
        SurfaceMeet::Empty => return Ok(Intersection::Empty),
        SurfaceMeet::Point(p) => return Ok(Intersection::Point(p)),
        SurfaceMeet::Coincident => return Ok(Intersection::Coincident),
        SurfaceMeet::Curves(cs) => cs,
    };
    let mut out = Vec::new();
    for c in cs {
        if !matches!(c, Conic::Line(_)) {
            let p = c.point(0.0);
            if !(on_face_nappe(a, p) && on_face_nappe(b, p)) {
                continue;
            }
        }
        out.push(match c {
            Conic::Line(l) => Curve::Line { o: l.point, dir: l.dir },
            Conic::Circle(k) => {
                let x = if libm::fabs(hint.x.dot(k.normal)) < 0.9 { hint.x } else { hint.y };
                Curve::Circle { f: Frame::new(k.centre, k.normal, x)?, r: k.radius }
            }
            Conic::Ellipse(e) => Curve::Ellipse { f: Frame::new(e.centre, e.normal, e.major)?, a: e.a, b: e.b },
            // Only a flat and a cone meet in these, and `intersect` has answered that pair.
            Conic::Parabola(_) | Conic::Hyperbola(_) => return Err(Refusal::BadRef { what: "a cone section lifted as another curve" }),
        });
    }
    Ok(if out.is_empty() { Intersection::Empty } else { Intersection::Curves(out) })
}
