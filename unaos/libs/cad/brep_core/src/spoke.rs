//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's section of a torus and a cylinder square to its axis (SPOKE, LEDGER SR1755): the edge
//! where a hand wheel's spoke runs into its rim, a cross hole goes through a shaft's rounded end, a drain leaves a pipe's bend.
//!
//! The torus has frame `g`, ring radius M, tube radius m; the cylinder frame `f` and radius `r`, its axis along d, square to g.z. With
//! e = g.z x d, one point per angle t about the CYLINDER's axis: the ruling there keeps its place across, y along e and z along g.z, both
//! waves in t. At height z the ring's radius is
//!
//!   rho = M + q  (the outer side of the tube)  or  M - q  (the inner),   q = sqrt(m^2 - z^2),
//!
//! and the ruling is there at x = + or - sqrt(rho^2 - y^2) along d. So a cylinder that keeps inside the tube's height meets the ring in up
//! to four closed curves, each exact, evaluated to rounding. (docs/dev/evidence/wave36-seat/cadjoin/sr1670.md called every such section four
//! roots of a quartic with no closed form. That holds only for a hole that leans to the ring's axis: there z changes along the ruling.)
//!
//! WHERE IT IS NOT SMOOTH. q comes to nothing where the hole is as high as the tube (it breaks out over the top), and x where a ruling
//! only touches the ring from the side. A section nearer than [`MIN_OFF`] to either is refused, with what to do. The inner side is
//! asked for only where a face has it ([`square_cuts`]): a shaft's rounded end is the outer side alone.

use crate::Refusal;
use crate::curve::{Curve, Frame};
use crate::surface::Surface;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, PI, TAU};
use geom_core::{Tol, Vec3};

/// How near its singular placings (module doc) a section is taken, as a part of the tube's radius, as conecyl.rs `MIN_OFF`.
pub const MIN_OFF: f64 = 1e-3;

/// A round cut not wholly inside the tube's height.
pub const OVER_TOP: &str = "a round hole or bar square to a ring or a rounded edge must keep inside the rounding's full height, twice its radius: this one \
                            passes its top or its bottom; make it narrower, or move it toward the middle of the rounding or clear of it";

/// A round cut that runs past the ring's side.
pub const PAST_SIDE: &str = "a round hole or bar runs past the side of the ring or the rounded edge it meets instead of into it; make it narrower, or move it \
                             toward the middle of the ring";

/// A round cut at a slant: there z changes along the ruling (module doc).
pub const SLANTED: &str = "a round hole or bar runs at a slant across a rounded edge or a bend: only one square to the ring, or along its axis, leaves an \
                           edge with an exact curve, so this one is not built; make it square, or keep it clear of the rounding";

/// The section (module doc).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spoke {
    /// The cylinder: its axis is f.z and t is the angle about it from f.x.
    pub f: Frame,
    pub r: f64,
    /// The torus as [`Surface::Torus`] writes it.
    pub g: Frame,
    pub major: f64,
    pub minor: f64,
    /// The outer side of the tube, and the side of the ring the cylinder's axis points to.
    pub outer: bool,
    pub far: bool,
    /// Whole turns added to v in a face's (u, v) ([`crate::section::Section::own`]); 0 in an edge.
    pub lift: f64,
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

/// a cos t + b sin t + c.
#[derive(Clone, Copy, Debug)]
struct Wave(f64, f64, f64);

impl Wave {
    /// Its value, slope and bend at (cos t, sin t).
    fn at(&self, c: f64, s: f64) -> [f64; 3] {
        let w = self.0 * c + self.1 * s;
        [w + self.2, self.1 * c - self.0 * s, -w]
    }
    fn swing(&self) -> f64 {
        libm::hypot(self.0, self.1)
    }
}

/// A complex number, for the curve's nearest rough place.
type C = (f64, f64);
fn mul(a: C, b: C) -> C {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}
fn root(a: C) -> C {
    let m = libm::hypot(a.0, a.1);
    let re = libm::sqrt(((m + a.0) * 0.5).max(0.0));
    let im = libm::sqrt(((m - a.0) * 0.5).max(0.0));
    (re, if a.1 < 0.0 { -im } else { im })
}

impl Spoke {
    fn side(&self) -> f64 {
        if self.outer { 1.0 } else { -1.0 }
    }
    fn way(&self) -> f64 {
        if self.far { 1.0 } else { -1.0 }
    }
    /// The direction across, and y and z as waves.
    fn waves(&self) -> (Vec3, Wave, Wave) {
        let e = self.g.z.cross(self.f.z);
        let at = self.f.o - self.g.o;
        let of = |v: Vec3| Wave(self.r * self.f.x.dot(v), self.r * self.f.y.dot(v), at.dot(v));
        (e, of(e), of(self.g.z))
    }

    /// The point, dP/dt and d2P/dt2 at t.
    pub fn eval(&self, t: f64) -> (Vec3, Vec3, Vec3) {
        let (e, wy, wz) = self.waves();
        let (c, s) = (libm::cos(t), libm::sin(t));
        let ([y, y1, y2], [z, z1, z2]) = (wy.at(c, s), wz.at(c, s));
        let (sg, wx) = (self.side(), self.way());
        let q = libm::sqrt(((self.minor - z) * (self.minor + z)).max(0.0));
        let q1 = -z * z1 / q;
        let q2 = -(z1 * z1 + z * z2 + q1 * q1) / q;
        let (rho, rho1, rho2) = (self.major + sg * q, sg * q1, sg * q2);
        let x = wx * libm::sqrt(((rho - y) * (rho + y)).max(0.0));
        let x1 = (rho * rho1 - y * y1) / x;
        let x2 = (rho1 * rho1 + rho * rho2 - y1 * y1 - y * y2 - x1 * x1) / x;
        let d = self.f.z;
        let put = |x: f64, y: f64, z: f64| d * x + e * y + self.g.z * z;
        (self.g.o + put(x, y, z), put(x1, y1, z1), put(x2, y2, z2))
    }

    pub fn point(&self, t: f64) -> Vec3 {
        self.eval(t).0
    }

    /// The parameter of a point on (or near) the curve, in [0, 2 pi).
    pub fn param(&self, p: Vec3) -> f64 {
        let (x, y, _) = self.f.local(p);
        wrap(libm::atan2(y, x))
    }

    /// THE parameter range of the arc from `p0` to `p1` along rising t, spelled as [`crate::CylCyl::range`] spells it.
    pub fn range(&self, p0: Vec3, p1: Vec3, closed: bool, tol: Tol) -> (f64, f64) {
        let ang = |p: Vec3| {
            let (x, y, _) = self.f.local(p);
            libm::atan2(y, x)
        };
        let t0 = ang(p0);
        if closed {
            return (t0, t0 + TAU);
        }
        let mut t1 = ang(p1);
        while t1 <= t0 + tol.ang {
            t1 += TAU;
        }
        (t0, t1)
    }

    /// The distance from a point to the curve near it: from the point's own angle, moved along the tangent until it settles.
    pub fn dist(&self, p: Vec3) -> f64 {
        let mut t = self.param(p);
        for _ in 0..4 {
            let (q, d, _) = self.eval(t);
            t += (p - q).dot(d) / d.dot(d);
        }
        self.point(t).dist(p)
    }

    /// The distance from a point to the arc [t0, t1].
    pub fn arc_dist(&self, t0: f64, t1: f64, p: Vec3) -> f64 {
        let t = t0 + wrap(self.param(p) - t0);
        let ends = self.point(t0).dist(p).min(self.point(t1).dist(p));
        if t <= t1 { self.dist(p).min(ends) } else { ends }
    }

    /// How far off the real line the curve's nearest rough place lies. z = +-m in closed form; rho = +-y by the zeros of
    /// (y^2 + z^2 - M^2 - m^2)^2 - 4 M^2 (m^2 - z^2), a polynomial of degree 8 in e^{it} that has both sides' zeros: one counts where this side's rho
    /// is the nearer to +-y; and the ring's own axis, rho = 0, on the inner side.
    fn depth(&self) -> f64 {
        let (_, wy, wz) = self.waves();
        let (mj, mn) = (self.major, self.minor);
        // sin of an angle = x + i y lies this far off the real line.
        let off = |x: f64, y: f64| libm::acosh(((libm::hypot(x + 1.0, y) + libm::hypot(x - 1.0, y)) * 0.5).max(1.0));
        let s = wz.swing();
        let mut near = off((mn - wz.2) / s, 0.0).min(off((mn + wz.2) / s, 0.0));
        if !self.outer {
            near = near.min(if mj > mn { off(-wz.2 / s, libm::sqrt((mj - mn) * (mj + mn)) / s) } else { 0.0 });
        }
        const N: usize = 16;
        let h: Vec<f64> = (0..N).map(|i| {
            let a = TAU * i as f64 / N as f64;
            let (c, s) = (libm::cos(a), libm::sin(a));
            let (y, z) = (wy.at(c, s)[0], wz.at(c, s)[0]);
            let k = y * y + z * z - mj * mj - mn * mn;
            k * k - 4.0 * mj * mj * (mn * mn - z * z)
        }).collect();
        let size = h.iter().fold(0.0f64, |m, x| m.max(libm::fabs(*x)));
        // Coefficients of w^-4 .. w^4, w = e^{it}.
        let mut poly: Vec<C> = (0..9).map(|k| {
            (0..N).fold((0.0, 0.0), |m, i| {
                let a = -TAU * (k as f64 - 4.0) * i as f64 / N as f64;
                (m.0 + h[i] * libm::cos(a) / N as f64, m.1 + h[i] * libm::sin(a) / N as f64)
            })
        }).collect();
        while poly.last().is_some_and(|c| libm::hypot(c.0, c.1) <= 1e-13 * size) {
            poly.pop();
            poly.remove(0);
        }
        for w in zeros(&poly) {
            let l = libm::hypot(w.0, w.1);
            // t = -i ln w.
            let (re, im) = (libm::atan2(w.1, w.0), -libm::log(l));
            let (cs, sn) = ((libm::cos(re) * libm::cosh(im), -libm::sin(re) * libm::sinh(im)), (libm::sin(re) * libm::cosh(im), libm::cos(re) * libm::sinh(im)));
            let wave = |v: &Wave| (v.0 * cs.0 + v.1 * sn.0 + v.2, v.0 * cs.1 + v.1 * sn.1);
            let (y, z) = (wave(&wy), wave(&wz));
            let zz = mul(z, z);
            let q = root((mn * mn - zz.0, -zz.1));
            let miss = |sg: f64| {
                let rho = (mj + sg * q.0, sg * q.1);
                libm::hypot(rho.0 - y.0, rho.1 - y.1).min(libm::hypot(rho.0 + y.0, rho.1 + y.1))
            };
            if miss(self.side()) <= miss(-self.side()) * 2.0 {
                near = near.min(libm::fabs(im));
            }
        }
        near
    }

    /// The longest piece of t a 16-point Gauss rule takes: 1.6 times [`Spoke::depth`], as [`crate::CylCyl::piece`].
    pub fn piece(&self) -> f64 {
        FRAC_PI_4.min(1.6 * self.depth())
    }

    /// The least q, rho and |x|, and the largest rho, over the whole curve, each bounded.
    fn bounds(&self) -> (f64, f64, f64, f64) {
        let (_, wy, wz) = self.waves();
        let (y, z) = (libm::fabs(wy.2) + wy.swing(), libm::fabs(wz.2) + wz.swing());
        let low = (libm::fabs(wz.2) - wz.swing()).max(0.0);
        let q = |z: f64| libm::sqrt(((self.minor - z) * (self.minor + z)).max(0.0));
        let (a, b) = (self.major + self.side() * q(z), self.major + self.side() * q(low));
        let (least, most) = (a.min(b), a.max(b));
        (q(z), least, libm::sqrt(((least - y) * (least + y)).max(0.0)), most)
    }

    /// A bound on |dP/dt|, for the whole curve: across it is the cylinder's own r, along it |x'| = |rho rho' - y y'| / |x|.
    pub fn speed(&self) -> f64 {
        let (_, wy, wz) = self.waves();
        let (q, _, x, rho) = self.bounds();
        let z = libm::fabs(wz.2) + wz.swing();
        let y = libm::fabs(wy.2) + wy.swing();
        libm::hypot(self.r, (rho * z * self.r / q + y * self.r) / x)
    }

    /// The largest |d2P/dt2| on [t0, t1], sampled as [`crate::ConeCyl::bend`] samples it.
    pub fn bend(&self, t0: f64, t1: f64) -> f64 {
        let n = libm::ceil(libm::fabs(t1 - t0) / self.piece() * 4.0).max(1.0) as usize;
        (0..=n).map(|i| self.eval(t0 + (t1 - t0) * i as f64 / n as f64).2.mag()).fold(self.r, f64::max)
    }

    /// The cylinder and the torus.
    pub fn surfaces(&self) -> [Surface; 2] {
        [Surface::Cylinder { f: self.f, r: self.r }, Surface::Torus { f: self.g, major: self.major, minor: self.minor }]
    }

    /// The same points run the other way: the cylinder in the frame turned over.
    pub fn turned(&self) -> Spoke {
        Spoke { f: Frame { o: self.f.o, x: self.f.x, y: -self.f.y, z: -self.f.z }, far: !self.far, ..*self }
    }

    /// The curve in a face of one of its two surfaces, `fr` that face's own frame (which may run the other way).
    pub fn on(&self, fr: &Frame) -> On {
        let small = libm::fabs(fr.z.dot(self.f.z)) > 0.5;
        let along = if small { self.f.z } else { self.g.z };
        On { c: *self, fr: *fr, small, sigma: if fr.z.dot(along) > 0.0 { 1.0 } else { -1.0 } }
    }
}

/// The zeros of a complex polynomial, its coefficients from the constant up, found together (Durand-Kerner).
fn zeros(poly: &[C]) -> Vec<C> {
    let n = poly.len().saturating_sub(1);
    if n == 0 {
        return Vec::new();
    }
    let lead = poly[n];
    let div = |a: C, b: C| {
        let m = b.0 * b.0 + b.1 * b.1;
        ((a.0 * b.0 + a.1 * b.1) / m, (a.1 * b.0 - a.0 * b.1) / m)
    };
    let mut z: Vec<C> = (0..n).map(|i| {
        let (a, l) = (0.4 + TAU * i as f64 / n as f64, if i % 2 == 0 { 0.8 } else { 1.3 });
        (libm::cos(a) * l, libm::sin(a) * l)
    }).collect();
    for _ in 0..400 {
        let mut moved = 0.0f64;
        for i in 0..n {
            let mut v = lead;
            for c in poly[..n].iter().rev() {
                let m = mul(v, z[i]);
                v = (m.0 + c.0, m.1 + c.1);
            }
            let mut w = lead;
            for j in 0..n {
                if j != i {
                    w = mul(w, (z[i].0 - z[j].0, z[i].1 - z[j].1));
                }
            }
            let s = div(v, w);
            if s.0.is_finite() && s.1.is_finite() {
                z[i] = (z[i].0 - s.0, z[i].1 - s.1);
                moved = moved.max(libm::hypot(s.0, s.1) / libm::hypot(z[i].0, z[i].1).max(1e-300));
            }
        }
        if moved < 1e-13 {
            break;
        }
    }
    z
}

/// The sections of a cylinder and a torus whose axes stand square (module doc), the outer side's two and the inner side's as `sides` asks for
/// them; or the sentence. `None` for any other two surfaces; no curve at all where the cylinder passes over, under or beside the ring.
pub fn square_cuts(a: &Surface, b: &Surface, sides: [bool; 2], tol: Tol) -> Option<Result<Vec<Curve>, Refusal>> {
    match (a, b) {
        (Surface::Cylinder { f, r }, Surface::Torus { f: g, major, minor }) | (Surface::Torus { f: g, major, minor }, Surface::Cylinder { f, r })
            if libm::fabs(f.z.dot(g.z)) <= tol.ang =>
        {
            Some(sections(f, *r, g, *major, *minor, sides, tol))
        }
        _ => None,
    }
}

fn sections(f: &Frame, r: f64, g: &Frame, major: f64, minor: f64, sides: [bool; 2], tol: Tol) -> Result<Vec<Curve>, Refusal> {
    let c = Spoke { f: *f, r, g: *g, major, minor, outer: true, far: true, lift: 0.0 };
    let (_, wy, wz) = c.waves();
    let slack = (MIN_OFF * minor).max(tol.lin);
    let (y, z) = (libm::fabs(wy.2), libm::fabs(wz.2));
    if z - r >= minor + tol.lin || y - r >= major + minor + tol.lin {
        return Ok(Vec::new());
    }
    if z + r > minor - slack {
        return Err(Refusal::Unsupported(OVER_TOP));
    }
    let mut out = Vec::new();
    for outer in [true, false] {
        if !sides[usize::from(!outer)] {
            continue;
        }
        let c = Spoke { outer, ..c };
        if y + r > c.bounds().1 - slack {
            return Err(Refusal::Unsupported(PAST_SIDE));
        }
        out.extend([false, true].map(|far| Curve::Spoke(Box::new(Spoke { far, ..c }))));
    }
    Ok(out)
}

/// How the section `c` meets the surface `s`, answered as `torcut::meets`: through the lines or circles `c`'s own cylinder and `s` have, against the
/// ring. `None` where those have no closed form.
pub(crate) fn meets(c: &Spoke, s: &Surface, tol: Tol) -> Result<Option<Option<Vec<(f64, bool)>>>, Refusal> {
    use crate::surface::{Intersection, intersect};
    if (0..9).all(|i| s.distance(c.point(TAU * i as f64 / 9.0)) <= tol.lin) {
        return Ok(Some(None));
    }
    let [by, ring] = c.surfaces();
    let cs = match (s, intersect(&by, s, tol)) {
        (Surface::Plane { .. } | Surface::Cylinder { .. }, Ok(Intersection::Curves(cs))) => cs,
        (Surface::Plane { .. } | Surface::Cylinder { .. }, Ok(Intersection::Empty)) => Vec::new(),
        _ => return Ok(None),
    };
    let mut out = Vec::new();
    for m in cs {
        let Some(hits) = crate::torcut::pierces(&m, &ring, tol)? else { return Ok(None) };
        for (t, touch) in hits.into_iter().flatten() {
            let p = m.point(t);
            let at = c.param(p);
            // The ruling meets the ring up to four times: those on this curve.
            if c.point(at).dist(p) <= tol.lin {
                out.push((at, touch));
            }
        }
    }
    Ok(Some(Some(out)))
}

/// A [`Spoke`] read in the (u, v) of a face on its cylinder or its torus.
#[derive(Clone, Copy, Debug)]
pub struct On {
    c: Spoke,
    fr: Frame,
    small: bool,
    sigma: f64,
}

impl On {
    /// The angle of the point off the ruling's own way about the ring, asin(y / rho), and its slope.
    fn lean(&self, t: f64) -> (f64, f64) {
        let c = &self.c;
        let (_, wy, wz) = c.waves();
        let (cs, sn) = (libm::cos(t), libm::sin(t));
        let ([y, y1, _], [z, z1, _]) = (wy.at(cs, sn), wz.at(cs, sn));
        let q = libm::sqrt(((c.minor - z) * (c.minor + z)).max(0.0));
        let (rho, rho1) = (c.major + c.side() * q, -c.side() * z * z1 / q);
        let x = libm::sqrt(((rho - y) * (rho + y)).max(0.0));
        (libm::atan2(y, x), (y1 * rho - y * rho1) / (rho * x))
    }

    /// The u gained from `ta` to `t`.
    pub fn du(&self, ta: f64, t: f64) -> f64 {
        if self.small { self.sigma * (t - ta) } else { self.sigma * self.c.way() * (self.lean(t).0 - self.lean(ta).0) }
    }

    pub fn v(&self, t: f64) -> f64 {
        if self.small {
            return self.fr.local(self.c.point(t)).2;
        }
        let z = self.c.waves().2.at(libm::cos(t), libm::sin(t))[0];
        let a = libm::asin((z / self.c.minor).clamp(-1.0, 1.0));
        self.sigma * if self.c.outer { a } else { PI - a } + self.c.lift
    }

    /// du/dt and dv/dt.
    pub fn speed(&self, t: f64) -> (f64, f64) {
        if self.small {
            return (self.sigma, self.c.eval(t).1.dot(self.fr.z));
        }
        let [z, z1, _] = self.c.waves().2.at(libm::cos(t), libm::sin(t));
        let q = libm::sqrt(((self.c.minor - z) * (self.c.minor + z)).max(0.0));
        (self.sigma * self.c.way() * self.lean(t).1, self.sigma * self.c.side() * z1 / q)
    }

    /// Where `f` changes sign on [a, b], halved to rounding.
    fn halve(mut a: f64, mut b: f64, f: impl Fn(f64) -> f64) -> f64 {
        let up = f(a) > 0.0;
        for _ in 0..60 {
            let m = (a + b) * 0.5;
            if (f(m) > 0.0) == up { a = m } else { b = m }
        }
        (a + b) * 0.5
    }

    /// The parameters where u turns back: none on the cylinder; on the ring where its slope changes sign, looked for a quarter of a piece apart.
    pub fn turns(&self) -> Vec<f64> {
        if self.small {
            return Vec::new();
        }
        let n = libm::ceil(TAU / self.c.piece() * 4.0) as usize;
        let at = |i: usize| TAU * i as f64 / n as f64;
        let slope = |t: f64| self.lean(t).1;
        // Once round, the last place is the first to the bit: a turning that stands there is counted once.
        let up: Vec<bool> = (0..n).map(|i| slope(at(i)) > 0.0).collect();
        (0..n).filter(|&i| up[i] != up[(i + 1) % n]).map(|i| On::halve(at(i), at(i + 1), slope)).collect()
    }

    /// The parameters where the curve has the absolute angle `u` in the face's frame: on the ring one on each stretch between its turnings
    /// that reaches it.
    fn at_u(&self, u: f64) -> Vec<f64> {
        let w = self.fr.x * libm::cos(u) + self.fr.y * libm::sin(u);
        let c = &self.c;
        if self.small {
            return alloc::vec![c.param(self.fr.o + w * c.r)];
        }
        let (along, across) = (w.dot(c.f.z) * c.way(), w.dot(c.g.z.cross(c.f.z)));
        if along <= 0.0 {
            return Vec::new();
        }
        let want = libm::atan2(across, along);
        let turns = self.turns();
        let off = |t: f64| self.lean(t).0 - want;
        (0..turns.len()).filter_map(|i| {
            let (a, b) = (turns[i], if i + 1 < turns.len() { turns[i + 1] } else { turns[0] + TAU });
            ((off(a) > 0.0) != (off(b) > 0.0)).then(|| On::halve(a, b, off))
        }).collect()
    }

    /// Every crossing (t, v) of the arc between `ta` and `tb` (either order) with the line of absolute angle `u`.
    pub fn cross_u(&self, ta: f64, tb: f64, u: f64) -> Vec<(f64, f64)> {
        let (lo, hi) = (ta.min(tb), ta.max(tb));
        self.at_u(u).into_iter().map(|t| lo + wrap(t - lo)).filter(|&t| t < hi).map(|t| (t, self.v(t))).collect()
    }

    /// The outward direction of the face's surface about its axis at t.
    pub fn out(&self, t: f64) -> Vec3 {
        let (x, y, _) = self.fr.local(self.c.point(t));
        (self.fr.x * x + self.fr.y * y) * (1.0 / libm::hypot(x, y))
    }

    /// The least and greatest v on [t0, t1], as [`crate::cylcyl::On::v_range`].
    pub fn v_range(&self, t0: f64, t1: f64) -> (f64, f64) {
        let n = libm::ceil((t1 - t0) / self.c.piece() * 4.0).max(1.0) as usize;
        let at = |i: usize| t0 + (t1 - t0) * i as f64 / n as f64;
        let slope = |t: f64| self.speed(t).1;
        let mut out = (self.v(t0).min(self.v(t1)), self.v(t0).max(self.v(t1)));
        for i in (0..n).filter(|&i| (slope(at(i)) > 0.0) != (slope(at(i + 1)) > 0.0)) {
            let v = self.v(On::halve(at(i), at(i + 1), slope));
            out = (out.0.min(v), out.1.max(v));
        }
        out
    }
}
