//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core rigid motion and reflection (VUGPATTERN, LEDGER SR1350; plan
//! arc M4): a body moved, or mirrored in a plane, exactly, kind by kind.
//!
//! A RIGID MOTION (geom_core's `Transform` with scale 1: p -> R p + t) maps every frame (o, x, y, z) to
//! (R o + t, R x, R y, R z): a right-handed frame stays right-handed, so every radius, cone slope, parameter range, uv
//! box, loop, `Face::reversed`, Id, Name and source is kept. A scaled transform refuses by name.
//!
//! A REFLECTION in the plane n . p = d (M p = p - 2 n (n . p - d), M v = v - 2 n (n . v)) is improper:
//! M a x M b = -M (a x b), so a reflected right-handed frame is left-handed. THE MAP, per kind (surface.rs:4-9 and
//! curve.rs's parametrizations):
//!
//! | kind                      | frame                    | parameters                     | `reversed` |
//! |---------------------------|--------------------------|--------------------------------|------------|
//! | circle, ellipse           | (M o, M x, M y, -M z)    | C'(t) = M C(t), same t          | (edge)     |
//! | line                      | (M o, M dir)             | same t                          | (edge)     |
//! | NURBS curve               | control points M c       | knots, weights, t kept          | (edge)     |
//! | plane                     | (M o, M x, -M y, M z)    | no uv box; normal M n           | kept       |
//! | cylinder, sphere, torus   | (M o, M x, M y, -M z)    | S'(u, v) = M S(u, -v): v -> -v  | kept       |
//! | cone                      | (M o, M x, M y, -M z)    | the same with k -> -k           | kept       |
//!
//! Every frame above is right-handed (M x x M y = -M z; M x x (-M y) = M z). On a surface of revolution one parameter
//! is reversed and the map is improper, two sign changes, so S'_u x S'_v at (u, -v) is M (S_u x S_v at (u, v)): every
//! face keeps `reversed`, and its outward normal at M p is M (its outward normal at p). What flips is the LOOP: every
//! loop's co-edge order is reversed and each co-edge's sense toggled (the same flip as bool.rs step 7's), so loops
//! still close, co-edges still pair and a planar outer loop is counter-clockwise about M n again. Every kind maps
//! exactly; none is refused. A mirrored face's source is `Source::Mirror { of }` (and each `also` entry likewise):
//! the mirror is a new operand with its own names; Ids and Names are kept.

use crate::Refusal;
use crate::curve::{Curve, Frame, NurbsCurve};
use crate::conic::ConeFlat;
use crate::conecyl::ConeCyl;
use crate::spoke::Spoke;
use crate::torcut::{Cutter, TorusCut};
use crate::cylcyl::CylCyl;
use crate::names::Source;
use crate::surface::Surface;
use crate::topo::{Brep, UvBox};
use alloc::boxed::Box;
use geom_core::{Degenerate, Plane, Transform, Vec3};

/// The rigid motion's rotation and translation, or the refusal: a scale other than 1, a zero quaternion, a
/// non-finite translation.
fn rigid(m: &Transform) -> Result<Transform, Refusal> {
    if m.scale != 1.0 {
        return Err(Refusal::Unsupported("scaled transform: a rigid motion has scale 1"));
    }
    Ok(Transform::new(m.rot, 1.0, m.trans)?)
}

/// A reflection: the unit normal and the plane's offset.
#[derive(Clone, Copy)]
struct Mirror {
    n: Vec3,
    d: f64,
}

impl Mirror {
    fn of(p: &Plane) -> Result<Mirror, Refusal> {
        if !p.d.is_finite() {
            return Err(Refusal::Degenerate(Degenerate::NonFinite));
        }
        let n = p.normal.normalize()?;
        // A plane already unit keeps its d; one re-normalized scales it with the normal.
        let d = p.d / p.normal.mag();
        Ok(Mirror { n, d })
    }
    fn point(&self, p: Vec3) -> Vec3 {
        p - self.n * (2.0 * (self.n.dot(p) - self.d))
    }
    fn vector(&self, v: Vec3) -> Vec3 {
        v - self.n * (2.0 * self.n.dot(v))
    }
}

fn moved_frame(f: &Frame, m: &Transform) -> Frame {
    Frame { o: m.apply_point(f.o), x: m.apply_vector(f.x), y: m.apply_vector(f.y), z: m.apply_vector(f.z) }
}

/// A circle / ellipse / revolution-surface frame reflected: (M o, M x, M y, -M z).
fn flip_z(f: &Frame, r: &Mirror) -> Frame {
    Frame { o: r.point(f.o), x: r.vector(f.x), y: r.vector(f.y), z: -r.vector(f.z) }
}

/// A plane frame reflected: (M o, M x, -M y, M z).
fn flip_y(f: &Frame, r: &Mirror) -> Frame {
    Frame { o: r.point(f.o), x: r.vector(f.x), y: -r.vector(f.y), z: r.vector(f.z) }
}

fn nurbs_map(n: &NurbsCurve, map: impl Fn(Vec3) -> Vec3) -> Result<NurbsCurve, Refusal> {
    NurbsCurve::new(n.degree(), n.knots().to_vec(), n.ctrl().iter().map(|&c| map(c)).collect(), n.weights().to_vec())
}

impl Curve {
    fn moved_by(&self, m: &Transform) -> Result<Curve, Refusal> {
        Ok(match self {
            Curve::Line { o, dir } => Curve::Line { o: m.apply_point(*o), dir: m.apply_vector(*dir) },
            Curve::Circle { f, r } => Curve::Circle { f: moved_frame(f, m), r: *r },
            Curve::Ellipse { f, a, b } => Curve::Ellipse { f: moved_frame(f, m), a: *a, b: *b },
            Curve::Nurbs(n) => Curve::Nurbs(nurbs_map(n, |c| m.apply_point(c))?),
            Curve::CylCyl(c) => Curve::CylCyl(Box::new(CylCyl { f: moved_frame(&c.f, m), g: moved_frame(&c.g, m), ..**c })),
            Curve::Conic(c) => Curve::Conic(Box::new(ConeFlat { f: moved_frame(&c.f, m), p: moved_frame(&c.p, m), ..**c })),
            Curve::ConeCyl(c) => Curve::ConeCyl(Box::new(ConeCyl { f: moved_frame(&c.f, m), g: moved_frame(&c.g, m), ..**c })),
            Curve::Spoke(c) => Curve::Spoke(Box::new(Spoke { f: moved_frame(&c.f, m), g: moved_frame(&c.g, m), ..**c })),
            Curve::Lean(c) => Curve::Lean(Box::new(c.moved(moved_frame(&c.f, m), moved_frame(&c.g, m)))),
            Curve::Torus(c) => {
                let by = match c.by {
                    Cutter::Flat(f) => Cutter::Flat(moved_frame(&f, m)),
                    Cutter::Round(f, r) => Cutter::Round(moved_frame(&f, m), r),
                };
                Curve::Torus(Box::new(TorusCut { g: moved_frame(&c.g, m), by, ..**c }))
            }
        })
    }

    fn reflected(&self, r: &Mirror) -> Result<Curve, Refusal> {
        Ok(match self {
            Curve::Line { o, dir } => Curve::Line { o: r.point(*o), dir: r.vector(*dir) },
            Curve::Circle { f, r: rad } => Curve::Circle { f: flip_z(f, r), r: *rad },
            Curve::Ellipse { f, a, b } => Curve::Ellipse { f: flip_z(f, r), a: *a, b: *b },
            Curve::Nurbs(n) => Curve::Nurbs(nurbs_map(n, |c| r.point(c))?),
            // CUT-CROSS (SR1562): the reflected frame's z runs back, so the larger root becomes the smaller.
            Curve::CylCyl(c) => Curve::CylCyl(Box::new(CylCyl { f: flip_z(&c.f, r), g: flip_z(&c.g, r), far: !c.far, ..**c })),
            // CUT-CONE (SR1627): as the cone itself is reflected (the slope negated), t the same angle.
            Curve::Conic(c) => Curve::Conic(Box::new(ConeFlat { f: flip_z(&c.f, r), k: -c.k, p: flip_y(&c.p, r), ..**c })),
            Curve::ConeCyl(c) => Curve::ConeCyl(Box::new(ConeCyl { f: flip_z(&c.f, r), g: flip_z(&c.g, r), k: -c.k, far: !c.far, ..**c })), // CONE-CYL (SR1665): both at once
            // SPOKE (SR1755): both axes run back; the tube's own two sides stay.
            Curve::Spoke(c) => Curve::Spoke(Box::new(Spoke { f: flip_z(&c.f, r), g: flip_z(&c.g, r), far: !c.far, ..**c })),
            Curve::Lean(c) => Curve::Lean(Box::new(c.reflected(flip_z(&c.f, r), flip_z(&c.g, r)))), // SLANTED-ROUND (SR1813)
            // CUT-TORUS (SR1720): the ring's v runs back, so the run in v is negated and taken the other way.
            Curve::Torus(c) => {
                let by = match c.by {
                    Cutter::Flat(f) => Cutter::Flat(flip_y(&f, r)),
                    Cutter::Round(f, w) => Cutter::Round(flip_z(&f, r), w),
                };
                Curve::Torus(Box::new(TorusCut { g: flip_z(&c.g, r), by, lo: -c.hi, hi: -c.lo, back: !c.back, ..**c }))
            }
        })
    }

    /// The curve moved by a rigid motion (scale 1): C'(t) = R C(t) + t, the same parameter.
    pub fn transformed(&self, m: &Transform) -> Result<Curve, Refusal> {
        self.moved_by(&rigid(m)?)
    }

    /// The curve reflected in `plane`: C'(t) = M C(t), the same parameter (the module doc's table).
    pub fn mirrored(&self, plane: &Plane) -> Result<Curve, Refusal> {
        self.reflected(&Mirror::of(plane)?)
    }
}

impl Surface {
    fn moved_by(&self, m: &Transform) -> Surface {
        match *self {
            Surface::Plane { f } => Surface::Plane { f: moved_frame(&f, m) },
            Surface::Cylinder { f, r } => Surface::Cylinder { f: moved_frame(&f, m), r },
            Surface::Cone { f, r0, k } => Surface::Cone { f: moved_frame(&f, m), r0, k },
            Surface::Sphere { f, r } => Surface::Sphere { f: moved_frame(&f, m), r },
            Surface::Torus { f, major, minor } => Surface::Torus { f: moved_frame(&f, m), major, minor },
        }
    }

    fn reflected(&self, r: &Mirror) -> Surface {
        match *self {
            Surface::Plane { f } => Surface::Plane { f: flip_y(&f, r) },
            Surface::Cylinder { f, r: rad } => Surface::Cylinder { f: flip_z(&f, r), r: rad },
            Surface::Cone { f, r0, k } => Surface::Cone { f: flip_z(&f, r), r0, k: -k },
            Surface::Sphere { f, r: rad } => Surface::Sphere { f: flip_z(&f, r), r: rad },
            Surface::Torus { f, major, minor } => Surface::Torus { f: flip_z(&f, r), major, minor },
        }
    }

    /// The surface moved by a rigid motion (scale 1): S'(u, v) = R S(u, v) + t, the same (u, v).
    pub fn transformed(&self, m: &Transform) -> Result<Surface, Refusal> {
        Ok(self.moved_by(&rigid(m)?))
    }

    /// The surface reflected in `plane`: a plane S'(u, v) = M S(u, -v) with normal M n; a cylinder, cone, sphere or
    /// torus S'(u, v) = M S(u, -v), so a uv box's v-range [v0, v1] becomes [-v1, -v0] (the module doc's table).
    pub fn mirrored(&self, plane: &Plane) -> Result<Surface, Refusal> {
        Ok(self.reflected(&Mirror::of(plane)?))
    }
}

fn mirror_src(s: &Source) -> Source {
    Source::Mirror { of: Box::new(s.clone()) }
}

impl Brep {
    /// The body moved by a rigid motion (geom_core `Transform` with scale 1): every point R p + t, every frame rotated
    /// and moved; topology, `reversed`, uv boxes, Ids, Names and sources unchanged. A scale other than 1 refuses
    /// `Unsupported("scaled transform: a rigid motion has scale 1")`.
    pub fn transformed(&self, m: &Transform) -> Result<Brep, Refusal> {
        let m = rigid(m)?;
        let mut b = self.clone();
        for v in &mut b.vertices {
            v.p = m.apply_point(v.p);
        }
        for e in &mut b.edges {
            e.curve = e.curve.moved_by(&m)?;
        }
        for f in &mut b.faces {
            f.surface = f.surface.moved_by(&m);
        }
        Ok(b)
    }

    /// The body reflected in `plane` (the module doc's table): every point M p, every curve and surface by its kind's
    /// map, a curved face's uv v-range negated, every loop reversed with its co-edges' senses toggled, `reversed` kept;
    /// every face source wrapped `Source::Mirror` (and each `also` entry); Ids and Names kept. A zero or non-finite
    /// normal refuses `Degenerate`.
    pub fn mirrored(&self, plane: &Plane) -> Result<Brep, Refusal> {
        let r = Mirror::of(plane)?;
        let mut b = self.clone();
        for v in &mut b.vertices {
            v.p = r.point(v.p);
        }
        for e in &mut b.edges {
            e.curve = e.curve.reflected(&r)?;
        }
        for f in &mut b.faces {
            f.surface = f.surface.reflected(&r);
            if let (Some(uv), false) = (f.uv, matches!(f.surface, Surface::Plane { .. })) {
                f.uv = Some(UvBox { u0: uv.u0, u1: uv.u1, v0: -uv.v1, v1: -uv.v0 });
            }
            f.src = mirror_src(&f.src);
            for a in f.also.iter_mut() {
                *a = mirror_src(a);
            }
            f.also.sort();
        }
        for l in &mut b.loops {
            l.coedges.reverse();
        }
        for c in &mut b.coedges {
            c.reversed = !c.reversed;
        }
        Ok(b)
    }
}
