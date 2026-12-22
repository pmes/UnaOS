//! CHARTER: Vug (CODEX §2, 3D) — shared-core: the curved edges a cut cylinder face may have, read one way (CUT-SLOPE, LEDGER
//! SR1626): its section with another cylinder ([`CylCyl`], SR1562) or with a flat that slopes across it ([`Oval`], an ellipse: a
//! rib running up to a boss, a mitred tube, a leaning side cut through a rounded corner).
//!
//! trim.rs walks a cut face by asking a curve for the turn it makes about the axis, its height, where it meets a line of constant
//! angle, its extremes and how finely to integrate it; [`Section`] and [`On`] are those questions, and the two curves the answers.
//!
//! THE ELLIPSE ON ITS CYLINDER. The plane's ellipse has its minor half-axis equal to the cylinder's radius and square to the axis,
//! its major half-axis leaning along it, and its centre on it. So the ellipse's own parameter IS the angle about the axis, from
//! where the major axis points, and the height is a cosine: u = u0 +- t, v = v0 + a (f.x . axis) cos t. Every answer is closed form.

use crate::curve::{Curve, Frame};
use crate::conic::ConeFlat;
use crate::cylcyl::{self, CylCyl};
use crate::quad;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, PI, TAU};
use geom_core::{Tol, Vec3};

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

/// An ellipse: `f.o + a cos t f.x + b sin t f.y` ([`Curve::Ellipse`]'s own fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oval {
    pub f: Frame,
    pub a: f64,
    pub b: f64,
}

impl Oval {
    fn curve(&self) -> Curve {
        Curve::Ellipse { f: self.f, a: self.a, b: self.b }
    }
    pub fn point(&self, t: f64) -> Vec3 {
        self.curve().point(t)
    }
    fn tangent(&self, t: f64) -> Vec3 {
        self.f.y * (self.b * libm::cos(t)) - self.f.x * (self.a * libm::sin(t))
    }
    fn angle(&self, p: Vec3) -> f64 {
        let (x, y, _) = self.f.local(p);
        libm::atan2(y / self.b, x / self.a)
    }
    /// The parameter of a point on (or near) the ellipse, in [0, 2 pi).
    pub fn param(&self, p: Vec3) -> f64 {
        wrap(self.angle(p))
    }
    /// THE parameter range of the arc from `p0` to `p1` along rising t, spelled as [`CylCyl::range`] spells it (and as step_core
    /// reads an ellipse's), so an edge made here and read back carries the same bits.
    pub fn range(&self, p0: Vec3, p1: Vec3, closed: bool, tol: Tol) -> (f64, f64) {
        let t0 = self.angle(p0);
        if closed {
            return (t0, t0 + TAU);
        }
        let mut t1 = self.angle(p1);
        while t1 <= t0 + tol.ang {
            t1 += TAU;
        }
        (t0, t1)
    }
    /// The distance from a point to the ellipse near it: from the point's own angle, moved along the tangent until it settles.
    pub fn dist(&self, p: Vec3) -> f64 {
        let mut t = self.param(p);
        for _ in 0..4 {
            let d = self.tangent(t);
            t += (p - self.point(t)).dot(d) / d.dot(d);
        }
        self.point(t).dist(p)
    }
    /// The distance from a point to the arc [t0, t1].
    pub fn arc_dist(&self, t0: f64, t1: f64, p: Vec3) -> f64 {
        let t = t0 + wrap(self.param(p) - t0);
        let ends = self.point(t0).dist(p).min(self.point(t1).dist(p));
        if t <= t1 { self.dist(p).min(ends) } else { ends }
    }
}

/// A curved edge of a cut cylinder or cone face (module doc). CUT-CONE (LEDGER SR1627): a flat across a cone, again a graph over the
/// angle about the axis, whichever conic it is (conic.rs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Section {
    Cross(CylCyl),
    Flat(Oval),
    Cone(ConeFlat),
}

impl Section {
    /// The section an edge's curve is; `None` for a line, a circle or a NURBS curve.
    pub fn of(c: &Curve) -> Option<Section> {
        match c {
            Curve::CylCyl(c) => Some(Section::Cross(**c)),
            Curve::Ellipse { f, a, b } => Some(Section::Flat(Oval { f: *f, a: *a, b: *b })),
            Curve::Conic(c) => Some(Section::Cone(**c)),
            _ => None,
        }
    }
    pub fn point(&self, t: f64) -> Vec3 {
        match self {
            Section::Cross(c) => c.point(t),
            Section::Flat(c) => c.point(t),
            Section::Cone(c) => c.point(t),
        }
    }
    pub fn param(&self, p: Vec3) -> f64 {
        match self {
            Section::Cross(c) => c.param(p),
            Section::Flat(c) => c.param(p),
            Section::Cone(c) => c.param(p),
        }
    }
    pub fn arc_dist(&self, t0: f64, t1: f64, p: Vec3) -> f64 {
        match self {
            Section::Cross(c) => c.arc_dist(t0, t1, p),
            Section::Flat(c) => c.arc_dist(t0, t1, p),
            Section::Cone(c) => c.arc_dist(t0, t1, p),
        }
    }
    /// [ta, tb] (either order) in pieces a 16-point Gauss rule takes (an ellipse's integrands on a cylinder are cosines: an eighth of
    /// a turn).
    pub(crate) fn pieces(&self, ta: f64, tb: f64) -> Vec<(f64, f64)> {
        match self {
            Section::Cross(c) => quad::pieces(ta, tb, c.piece()).collect(),
            Section::Flat(_) => quad::pieces(ta, tb, FRAC_PI_4).collect(),
            Section::Cone(c) => c.pieces(ta, tb),
        }
    }
    /// The curve in a cylinder or cone face it lies on, `fr` that face's own frame.
    pub fn on(&self, fr: &Frame) -> On {
        match self {
            Section::Cross(c) => On::Cross(c.on(fr)),
            Section::Flat(c) => On::Flat(FlatOn {
                c: *c,
                fr: *fr,
                sigma: if c.f.z.dot(fr.z) > 0.0 { 1.0 } else { -1.0 },
                u0: libm::atan2(c.f.x.dot(fr.y), c.f.x.dot(fr.x)),
            }),
            Section::Cone(c) => On::Cone(ConeOn {
                c: *c,
                fr: *fr,
                sigma: if c.f.z.dot(fr.z) > 0.0 { 1.0 } else { -1.0 },
                u0: libm::atan2(c.f.x.dot(fr.y), c.f.x.dot(fr.x)),
            }),
        }
    }
}

/// An [`Oval`] read in the (u, v) of its cylinder.
#[derive(Clone, Copy, Debug)]
pub struct FlatOn {
    c: Oval,
    fr: Frame,
    sigma: f64,
    u0: f64,
}

/// CUT-CONE (SR1627): a [`ConeFlat`] read in the (u, v) of its cone, whose frame may start elsewhere on the axis or run back.
#[derive(Clone, Copy, Debug)]
pub struct ConeOn {
    c: ConeFlat,
    fr: Frame,
    sigma: f64,
    u0: f64,
}

/// A [`Section`] read in the (u, v) of a face it lies on.
#[derive(Clone, Copy, Debug)]
pub enum On {
    Cross(cylcyl::On),
    Flat(FlatOn),
    Cone(ConeOn),
}

impl On {
    /// The u gained from `ta` to `t`.
    pub fn du(&self, ta: f64, t: f64) -> f64 {
        match self {
            On::Cross(o) => o.du(ta, t),
            On::Flat(o) => o.sigma * (t - ta),
            On::Cone(o) => o.sigma * (t - ta),
        }
    }
    pub fn v(&self, t: f64) -> f64 {
        match self {
            On::Cross(o) => o.v(t),
            On::Flat(o) => o.fr.local(o.c.point(t)).2,
            On::Cone(o) => o.fr.local(o.c.point(t)).2,
        }
    }
    /// du/dt and dv/dt.
    pub fn speed(&self, t: f64) -> (f64, f64) {
        match self {
            On::Cross(o) => o.speed(t),
            On::Flat(o) => (o.sigma, o.c.tangent(t).dot(o.fr.z)),
            On::Cone(o) => (o.sigma, o.c.tangent(t).dot(o.fr.z)),
        }
    }
    /// The parameters where u turns back (an ellipse never does).
    pub fn turns(&self) -> Vec<f64> {
        match self {
            On::Cross(o) => o.turns(),
            On::Flat(_) | On::Cone(_) => Vec::new(),
        }
    }
    /// Every crossing (t, v) of the arc between `ta` and `tb` (either order) with the line of absolute angle `u`.
    pub fn cross_u(&self, ta: f64, tb: f64, u: f64) -> Vec<(f64, f64)> {
        match self {
            On::Cross(o) => o.cross_u(ta, tb, u),
            On::Flat(FlatOn { sigma, u0, .. }) | On::Cone(ConeOn { sigma, u0, .. }) => {
                let (lo, hi) = (ta.min(tb), ta.max(tb));
                let t = lo + wrap(sigma * (u - u0) - lo);
                if t < hi { alloc::vec![(t, self.v(t))] } else { Vec::new() }
            }
        }
    }
    /// The outward direction of the face's cylinder at t.
    pub fn out(&self, t: f64) -> Vec3 {
        match self {
            On::Cross(o) => o.out(t),
            On::Flat(o) => {
                let (x, y, _) = o.fr.local(o.c.point(t));
                (o.fr.x * x + o.fr.y * y) * (1.0 / libm::hypot(x, y))
            }
            // From the angle itself: exact however near the axis the curve runs.
            On::Cone(o) => o.c.f.x * libm::cos(t) + o.c.f.y * libm::sin(t),
        }
    }
    /// The least and greatest v on [t0, t1] (a flat's section's: its ends, and its two tips when they lie between).
    pub fn v_range(&self, t0: f64, t1: f64) -> (f64, f64) {
        match self {
            On::Cross(o) => o.v_range(t0, t1),
            On::Flat(_) | On::Cone(_) => {
                let at = if let On::Cone(o) = self { o.c.tips() } else { [0.0, PI] };
                let tips = at.into_iter().map(|t| t0 + wrap(t - t0)).filter(|t| *t < t1);
                tips.chain([t0, t1]).map(|t| self.v(t)).fold((f64::INFINITY, f64::NEG_INFINITY), |m, v| (m.0.min(v), m.1.max(v)))
            }
        }
    }
}
