//! CHARTER: Vug (CODEX §2, 3D) — shared-core: step_core's flat / cone section (CUT-CONE, LEDGER SR1627): the edge a flat cuts
//! across a cone (a bolt head's crown, a keyway in a chamfered bore), out and back.
//!
//! Written as an INTERSECTION_CURVE, as cross.rs's is, but its 3D curve is the conic itself (ELLIPSE, PARABOLA or HYPERBOLA), which any
//! reader has; the PLANE and the CONICAL_SURFACE stand beside it. Where rounding leaves that conic more than a tenth of Tol.lin off the edge (a hyperbola
//! or an ellipse all but a parabola, its centre kilometres away) a spline is written instead, as cross.rs's. The largest distance measured
//! stands in the entity's name. Read back, the curve is the two surfaces' own section again and the conic says only which way it runs.

use crate::Refusal;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use brep_core::geom_core::{self, Conic, Line, SurfaceMeet, plane_cone};
use brep_core::{ConeFlat, Curve, Frame, Intersection, NurbsCurve, Surface, Tol, Vec3, intersect};

/// The distances measured along an edge.
const PROBES: usize = 64;

/// A conic in its STEP entity's own terms.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Carrier {
    Ellipse { f: Frame, a: f64, b: f64 },
    Parabola { f: Frame, focal: f64 },
    Hyperbola { f: Frame, a: f64, b: f64 },
}

impl Carrier {
    pub(crate) fn frame(&self) -> &Frame {
        match self {
            Carrier::Ellipse { f, .. } | Carrier::Parabola { f, .. } | Carrier::Hyperbola { f, .. } => f,
        }
    }
    /// The point at the entity's parameter (Part 42).
    fn at(&self, u: f64) -> Vec3 {
        match self {
            Carrier::Ellipse { f, a, b } => f.at(a * libm::cos(u), b * libm::sin(u), 0.0),
            Carrier::Parabola { f, focal } => f.at(focal * u * u, 2.0 * focal * u, 0.0),
            Carrier::Hyperbola { f, a, b } => f.at(a * libm::cosh(u), b * libm::sinh(u), 0.0),
        }
    }
    /// The distance from a point of the exact edge to the conic, at the parameter its place in the conic's frame has.
    fn off(&self, p: Vec3) -> f64 {
        let (x, y, _) = self.frame().local(p);
        let u = match self {
            Carrier::Ellipse { a, b, .. } => libm::atan2(y / b, x / a),
            Carrier::Parabola { focal, .. } => y / (2.0 * focal),
            Carrier::Hyperbola { b, .. } => libm::asinh(y / b),
        };
        self.at(u).dist(p)
    }
    /// Points about the vertex in the entity's own direction, no farther across the axis than the half chord through the focus: near
    /// the curve's own size, however far off its centre is.
    pub(crate) fn guide(&self) -> Vec<Vec3> {
        let w = match self {
            Carrier::Ellipse { a, b, .. } => libm::atan(b / a),
            Carrier::Parabola { .. } => 1.0,
            Carrier::Hyperbola { a, b, .. } => libm::asinh(b / a),
        };
        (0..=16).map(|i| self.at(w * (i as f64 - 8.0) / 8.0)).collect()
    }
}

/// The conic an edge lies on, its frame turned so that it runs as the edge does, and the largest distance measured from the edge.
pub(crate) fn carrier(c: &ConeFlat, t0: f64, t1: f64, tol: Tol) -> Option<(Carrier, f64)> {
    let plane = geom_core::Plane { normal: c.p.z, d: c.p.z.dot(c.p.o) };
    let cone = geom_core::Cone::new(c.f.o - c.f.z * (c.r0 / c.k), c.f.z, libm::fabs(c.k)).ok()?;
    let Ok(SurfaceMeet::Curves(cs)) = plane_cone(&plane, &cone, tol) else { return None };
    let tm = (t0 + t1) * 0.5;
    let way = c.tangent(tm);
    // An ellipse runs about its normal; a parabola and a hyperbola run up their y axis.
    let at = |o: Vec3, n: Vec3, x: Vec3| Frame::new(o, n, x).ok();
    let turn = |f: Frame| Frame { o: f.o, x: f.x, y: -f.y, z: -f.z };
    let mut best: Option<(Carrier, f64)> = None;
    for k in cs {
        let got = match k {
            Conic::Ellipse(e) => {
                let f = at(e.centre, e.normal, e.major)?;
                let ccw = (c.point(tm) - f.o).cross(way).dot(f.z) > 0.0;
                Carrier::Ellipse { f: if ccw { f } else { turn(f) }, a: e.a, b: e.b }
            }
            Conic::Parabola(e) => {
                let f = at(e.vertex, e.normal, e.axis)?;
                Carrier::Parabola { f: if way.dot(f.y) > 0.0 { f } else { turn(f) }, focal: e.focal }
            }
            Conic::Hyperbola(e) => {
                let f = at(e.centre, e.normal, e.major)?;
                Carrier::Hyperbola { f: if way.dot(f.y) > 0.0 { f } else { turn(f) }, a: e.a, b: e.b }
            }
            Conic::Line(Line { .. }) | Conic::Circle(_) => return None,
        };
        let off = (0..=PROBES).map(|i| got.off(c.point(t0 + (t1 - t0) * i as f64 / PROBES as f64))).fold(0.0, f64::max);
        if best.map_or(true, |b| off < b.1) {
            best = Some((got, off));
        }
    }
    best.filter(|b| b.1 <= tol.lin * 0.1)
}

/// The spline written where no conic follows the edge ([`carrier`] is `None`), and its largest distance from it.
pub(crate) fn spline(c: &ConeFlat, t0: f64, t1: f64, tol: Tol) -> Result<(NurbsCurve, f64), Refusal> {
    crate::cross::follow(&|t| c.eval(t), t0, t1, 8, tol).map_err(|what| Refusal::Unwritable { what })
}

/// The entity's name: what it is and the measured distance.
pub(crate) fn label(off: f64) -> String {
    format!("section of a plane and a cone; the curve is within {off:.1e} mm of it")
}

/// The exact section of a plane and a cone, run the way `pts` (points of the file's own curve, in order) runs, or what is wrong.
pub(crate) fn exact(pts: &[Vec3], s: &[Surface; 2], tol: Tol) -> Result<Curve, String> {
    let c = match intersect(&s[0], &s[1], tol) {
        Ok(Intersection::Curves(cs)) => match cs.into_iter().next() {
            Some(Curve::Conic(c)) => *c,
            _ => return Err(String::from("INTERSECTION_CURVE of a plane and a cone that is a circle or two lines")),
        },
        Ok(_) => return Err(String::from("INTERSECTION_CURVE of a plane and a cone that do not cross")),
        Err(e) => return Err(format!("INTERSECTION_CURVE of a plane and a cone: {e:?}")),
    };
    let off = pts.iter().map(|p| c.dist(*p)).fold(0.0, f64::max);
    if !(off <= tol.lin) {
        return Err(format!("INTERSECTION_CURVE whose curve is {off:.1e} mm off its plane and cone's section"));
    }
    let m = pts.len() / 2;
    let along = (pts[m + 1] - pts[m]).dot(c.tangent(c.param(pts[m]))) > 0.0;
    Ok(Curve::Conic(Box::new(if along { c } else { c.turned() })))
}
