//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's cut cylinder face (CUT-CURVED, LEDGER SR1559): the region of a
//! cylinder face whose loops are not its uv rectangle (a keyway, a slot, a flat ending part way along a shaft).
//!
//! A cylinder face keeps `Face::uv` as the BOUNDING box of its region; the region is its loops. Every co-edge of a cut
//! face lies along the axis (a line: u constant) or around it (a coaxial circle: v constant), so in the unrolled plane
//! (u, v) each loop is a rectilinear polygon, and nothing about it needs a tolerance:
//! - [`Region::Box`] when every co-edge is a circle (a seamless band) or the face has no inner loop and every turn of
//!   its outer loop has one sign (a rectilinear loop turning one way only is a rectangle): the stored box itself, so
//!   every face built before SR1559 integrates, tessellates and classifies bit for bit as it did;
//! - otherwise [`Region::Cells`]: each loop unrolled by an exact walk (anchored at an arc's midpoint, whose angle is
//!   never the seam's, and advanced by each arc's own parameter span), then the u-slab decomposition: the slabs between
//!   consecutive distinct u values, in each the v-intervals by even-odd over the arcs across it. The cells are disjoint
//!   rectangles whose union is the region; mass.rs integrates each one exactly as it integrates a box;
//! - [`Region::Traced`] when a co-edge is a cross section (CUT-CROSS, LEDGER SR1562: cylcyl.rs, a cross hole or a round
//!   keyway end) or a sloped flat's ellipse (CUT-SLOPE, LEDGER SR1626; section.rs reads both one way): the same walk, each such piece carrying its own arc of the exact curve ([`Bow`]). The region is read from
//!   the pieces themselves: mass.rs integrates round them, [`holds`] counts the exact crossings of the line u = constant,
//!   [`sample`] finds a point inside. Nothing about it is a polyline.
//!
//! Refused by name: a loop that advances about the axis without closing (`WINDS`); a loop with no arc; an odd crossing
//! count (loops that do not bound a region).
//!
//! CUT-CONE (LEDGER SR1627): a CONE face is walked the same way, its rulings where a cylinder's lines are, a flat's section a
//! [`Bow`] like the others. [`Round`] is what the walk reads of either surface: the radius r0 + k v, k = 0 on a cylinder, where it is
//! r to the bit. A cut cone face is always `Traced`. One that reaches the cone's tip is refused ([`ON_TIP`]).
//!
//! CUT-TORUS (LEDGER SR1721): a TORUS face is walked the same way again, v its angle about the tube, a
//! circle about the tube standing where a cylinder's line does ([`Round::rung`]), a flat's or a parallel round cut's section (torcut.rs) a
//! [`Bow`]. Always `Traced` too. Refused: one that comes to the ring's axis ([`ON_AXIS`]).
//!
//! CUT-WHOLE-TUBE (LEDGER SR1756): one right round its tube (a pipe's bend, a hand wheel's rim) has a seam, a ring about the axis where v is both v0 and
//! v0 + 2 pi, as a whole cylinder has one along it. Its unrolled plane is a box again, [`Round::whole`], and only a point ON the seam has two places in
//! it: a circle about the tube and a section are read from their middles, the seam itself from which way it is run ([`Round::ring_v`]).
//!
//! CUT-BALL-FACE (LEDGER SR1930): a SPHERE face is walked as a torus whose ring has no radius: r0 = 0 and m the ball's radius, so v is the latitude
//! and the distance from the axis m cos v, which is nothing at the two poles only. A circle through both poles stands where a cylinder's line does,
//! one about the axis where its rim does, and any other is a [`Bow`] (ballcut.rs). Always `Traced`.
//!
//! BALL-FACE-POLE (LEDGER SR1933): a pole the face holds is a vertex its seam runs to, and in (u, v) the whole side v = +-pi / 2: no edge runs along it, so the
//! loop's u would not come back. [`unrolled`] lays a level [`Piece`] there ([`Piece::pole`]), from the meridian the loop comes up to the one it leaves by, with the
//! region on its left ([`Round::round_pole`]). Its distance from the axis is nothing, so it has no length, area or volume; it closes the walk. Refused: an
//! edge that passes a pole the face holds and is no meridian ([`BY_POLE`]), and a face that holds a pole no edge runs to ([`ON_POLE`]).

use crate::Refusal;
use crate::curve::{Curve, Frame};
use crate::quad::nodes16;
use crate::section::Section;
use crate::surface::Surface;
use crate::topo::{Brep, UvBox};
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use geom_core::{Tol, Vec3};

/// The sentence for a cut whose region goes all the way round the axis with no seam to bound it.
pub const WINDS: &str = "a cut region that winds about the axis: the cut takes away a full ring of the cylinder face; \
                         cut it in two steps, or make the ring a separate revolve";

/// CUT-CONE (SR1627): the sentence for a cut of a cone face that runs to the cone's tip.
pub const ON_TIP: &str = "a cut across a cone that comes to its point: that is not built yet; a hole or a flat square to \
                          the cone's own line builds; else blunt the point by a small flat, or make the cut before the point";

/// CUT-TORUS (LEDGER SR1721): the sentence for a cut of a rounding that comes to the ring's own axis.
pub const ON_AXIS: &str = "a cut across a rounding that comes to a point (the corner of a foot rounded all round, a rim rounded to the middle): \
                           that is not built yet; make the cut first and round after, or keep it clear of that corner";

/// CUT-WHOLE-TUBE (LEDGER SR1756): the sentence for a cut whose region goes right round a tube with no seam to bound it.
pub const WHOLE_TUBE: &str = "a cut takes a whole ring out of a pipe's bend or a round bar's: make it in two steps, or draw what is left as pieces";

/// CUT-BALL-FACE (LEDGER SR1930): the sentence for a cut of a ball face that holds one of its poles.
pub const ON_POLE: &str = "a cut across a ball face that holds the point it was turned about, and no edge of the face runs to that point: that is not built; draw the ball as \
                           an outline turned right round";

/// BALL-FACE-POLE (LEDGER SR1933): the sentence for a cut whose edge runs through that point, or as near it as cannot be told apart.
pub const BY_POLE: &str = "the edge of a cut runs through the point a ball face was turned about (the top of a dome, the end of a knob), or within the tolerance of it: \
                           move the cut a little to one side, or let a flat hold the whole line the ball was turned about";

/// CUT-BALL-FACE (SR1930): how far, in millimetres, a circle on a ball may stray from one about the axis, or from one through the poles, and be read
/// as that: a thousandth of the tolerance, as two rounds of one width (SR1816). Past it the exact reading takes over, and agrees there.
pub const NEARLY: f64 = 1e-9;

/// CUT-CONE (SR1627): a cylinder or cone surface as the walk reads it (module doc). CUT-TORUS (SR1721): or a torus, v its angle about the
/// tube, taken at the turn nearest the middle of the face's box: every point has one v but those on the seam of a face right round the tube.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub f: Frame,
    pub r0: f64,
    /// The radius gained per unit of v (0 on a cylinder).
    pub k: f64,
    /// CUT-TORUS (SR1721): the tube's radius (r0 the ring's), 0 on a cylinder or cone; and the middle of the face's box in v.
    pub m: f64,
    pub vm: f64,
    /// CUT-WHOLE-TUBE (LEDGER SR1756): right round the tube: `vm` stands half way round from the face's own seam, the ring at v0 that is v1 too.
    pub whole: bool,
}

impl Round {
    /// `None` for a plane, a sphere or a torus.
    pub fn of(s: &Surface) -> Option<Round> {
        match *s {
            Surface::Cylinder { f, r } => Some(Round { f, r0: r, k: 0.0, m: 0.0, vm: 0.0, whole: false }),
            Surface::Cone { f, r0, k } => Some(Round { f, r0, k, m: 0.0, vm: 0.0, whole: false }),
            _ => None,
        }
    }
    /// CUT-TORUS (SR1721): the same of a face, which may lie on a torus, or on a ball (SR1930, module doc); `None` for a plane.
    pub fn face(s: &Surface, uv: &UvBox) -> Option<Round> {
        match *s {
            Surface::Torus { f, major, minor } => Some(Round { f, r0: major, k: 0.0, m: minor, vm: (uv.v0 + uv.v1) * 0.5, whole: uv.v1 - uv.v0 >= TAU - 1e-6 }),
            Surface::Sphere { f, r } => Some(Round { f, r0: 0.0, k: 0.0, m: r, vm: (uv.v0 + uv.v1) * 0.5, whole: false }),
            _ => Round::of(s),
        }
    }
    /// The v of a point on the surface.
    pub fn v_of(&self, p: Vec3) -> f64 {
        let (x, y, z) = self.f.local(p);
        if self.m == 0.0 {
            return z;
        }
        let v = libm::atan2(z, libm::hypot(x, y) - self.r0);
        v + TAU * libm::round((self.vm - v) / TAU)
    }
    pub fn point(&self, u: f64, v: f64) -> Vec3 {
        let z = if self.m == 0.0 { v } else { self.m * libm::sin(v) };
        self.f.o + (self.f.x * libm::cos(u) + self.f.y * libm::sin(u)) * self.at(v) + self.f.z * z
    }
    /// CUT-WHOLE-TUBE (SR1756): the v at both ends of a run of the circle `c` about the tube. On a face right round the tube its ends may stand on the
    /// seam, where v has two values: read off its middle, which never does (the seam splits every edge that crosses it), and its own length.
    pub fn rung_v(&self, c: &Curve, ta: f64, tb: f64) -> (f64, f64) {
        match c {
            Curve::Circle { f, .. } if self.whole => {
                let out = f.o - self.f.o;
                let up = if f.z.dot(out.cross(self.f.z)) > 0.0 { 1.0 } else { -1.0 };
                let (mid, half) = (self.v_of(c.point((ta + tb) * 0.5)), (tb - ta) * up * 0.5);
                (self.at_seam(mid - half), self.at_seam(mid + half))
            }
            _ => (self.v_of(c.point(ta)), self.v_of(c.point(tb))),
        }
    }
    /// CUT-WHOLE-TUBE (SR1756): the v of a ring about the axis that a loop with the region on its left runs along at `v`, `on` its way in u: the seam
    /// bounds what is above it when run forward (v0) and what is below when run back (v1).
    pub fn ring_v(&self, v: f64, on: f64) -> f64 {
        let seam = self.vm - PI;
        if self.whole && libm::fabs(libm::remainder(v - seam, TAU)) <= 1e-9 {
            if on > 0.0 { seam } else { seam + TAU }
        } else {
            v
        }
    }
    /// The v of an arc's end: a section's own where it may stand on the seam.
    pub(crate) fn bow_v(&self, w: &Bow, t: f64) -> f64 {
        self.at_seam(w.c.on(&self.f).v(t))
    }
    /// An end that stands on the seam to within rounding, on it to the bit, below or above.
    fn at_seam(&self, v: f64) -> f64 {
        let seam = self.vm - PI;
        [seam, seam + TAU].into_iter().find(|s| libm::fabs(v - s) <= 1e-9).unwrap_or(v)
    }
    /// How far apart two tube angles are, the short way round (on a cylinder or a cone two heights).
    fn apart(&self, a: f64, b: f64) -> f64 {
        let d = libm::fabs(a - b);
        if self.m > 0.0 && d > PI { libm::fabs(d - TAU) } else { d }
    }
    /// CUT-BALL-FACE (SR1930): whether this is a ball: a torus's reading whose ring has no radius.
    pub fn is_ball(&self) -> bool {
        self.m > 0.0 && self.r0 == 0.0
    }
    /// CUT-BALL-FACE (SR1930): whether a circle on a ball is one about its axis: no point of it strays from that by more than [`NEARLY`].
    pub fn level(&self, c: &Curve) -> bool {
        let Curve::Circle { f, r } = c else { return false };
        let d = f.o - self.f.o;
        r * libm::hypot(f.x.dot(self.f.z), f.y.dot(self.f.z)) + (d - self.f.z * d.dot(self.f.z)).mag() <= NEARLY
    }
    /// CUT-BALL-FACE (SR1930): the v of circle (`f`, `r`) about a ball's axis: that of its middle's height, which a hair's lean does not move.
    pub(crate) fn level_v(&self, f: &Frame, r: f64) -> f64 {
        libm::atan2((f.o - self.f.o).dot(self.f.z), r)
    }
    /// BALL-FACE-POLE (SR1933): the pole of a ball, +pi / 2 or -pi / 2, that `p` is; None for any other point, or surface.
    pub fn pole(&self, p: Vec3) -> Option<f64> {
        let (x, y, z) = self.f.local(p);
        (self.is_ball() && libm::hypot(x, y) <= NEARLY).then_some(if z > 0.0 { FRAC_PI_2 } else { -FRAC_PI_2 })
    }
    /// BALL-FACE-POLE (SR1933): the u gained along the pole `v` by a loop that comes to it at angle `from` and leaves at `to`, the region on its left: back
    /// round the upper pole, on round the lower one, by more than nothing and at most a whole turn (a seam, met and left at one angle).
    pub(crate) fn round_pole(&self, v: f64, from: f64, to: f64) -> f64 {
        let up = v > 0.0;
        let d = if up { from - to } else { to - from };
        let d = libm::fmod(libm::fmod(d, TAU) + TAU, TAU);
        let d = if d <= 1e-9 { d + TAU } else { d };
        if up { -d } else { d }
    }
    /// The angle about the axis an edge at one u stands at: read off its middle, which is no pole.
    pub(crate) fn rung_u(&self, c: &Curve, ta: f64, tb: f64) -> f64 {
        let (x, y, _) = self.f.local(c.point((ta + tb) * 0.5));
        libm::atan2(y, x)
    }
    /// Whether an edge of the face stands at one u: a line, a torus's circle about its tube, or a ball's through both its poles.
    pub fn rung(&self, c: &Curve) -> bool {
        match c {
            Curve::Line { .. } => true,
            Curve::Circle { f, r } if self.is_ball() => {
                // The flat through the axis that lies nearest the circle's own.
                let across = f.z - self.f.z * f.z.dot(self.f.z);
                let l = across.mag();
                l > 0.5 && {
                    let n = across * (1.0 / l);
                    libm::fabs((f.o - self.f.o).dot(n)) + r * libm::hypot(f.x.dot(n), f.y.dot(n)) <= NEARLY
                }
            }
            Curve::Circle { f, .. } => self.m > 0.0 && libm::fabs(f.z.dot(self.f.z)) < 0.5,
            _ => false,
        }
    }
    pub fn at(&self, v: f64) -> f64 {
        if self.m == 0.0 { self.r0 + self.k * v } else { self.r0 + self.m * libm::cos(v) }
    }
    /// The length along a ruling per unit of v.
    pub fn slant(&self) -> f64 {
        if self.m == 0.0 { libm::sqrt(1.0 + self.k * self.k) } else { self.m }
    }
    /// The tube's angle `a` at some turn inside the box.
    fn passes(&self, uv: &UvBox, a: f64) -> bool {
        self.m > 0.0 && uv.v0 + libm::fmod(libm::fmod(a - uv.v0, TAU) + TAU, TAU) <= uv.v1
    }
    /// The largest radius on a face's box: the scale of its unrolled plane.
    pub fn wide(&self, uv: &UvBox) -> f64 {
        if self.passes(uv, 0.0) { self.r0 + self.m } else { self.at(uv.v0).max(self.at(uv.v1)) }
    }
    /// The least.
    pub fn slim(&self, uv: &UvBox) -> f64 {
        if self.passes(uv, PI) { self.r0 - self.m } else { self.at(uv.v0).min(self.at(uv.v1)) }
    }
}

/// A curved face's region in its surface's (u, v).
#[derive(Clone, Debug, PartialEq)]
pub enum Region {
    /// The face is its uv rectangle.
    Box(UvBox),
    /// A cut cylinder face: disjoint uv rectangles whose union is the face.
    Cells(Vec<UvBox>),
    /// CUT-CROSS (SR1562): a cylinder face some of whose pieces are cross sections, or a cut cone face (SR1627): its loops, unrolled.
    Traced(Vec<Vec<Piece>>),
}

/// CUT-CROSS (SR1562): the arc of a cross section a co-edge runs, from `ta` to `tb` (tb < ta when it runs back).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bow {
    pub c: Section,
    pub ta: f64,
    pub tb: f64,
}

/// One co-edge of a cut face, unrolled: from (u_a, v_a) to (u_b, v_b); u_a == u_b on a line, v_a == v_b on an arc; a
/// cross section's arc carries its curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub ua: f64,
    pub va: f64,
    pub ub: f64,
    pub vb: f64,
    pub bow: Option<Bow>,
}

impl Piece {
    /// BALL-FACE-POLE (SR1933): whether this is a pole of a ball face, no edge's.
    pub fn pole(&self, s: &Round) -> bool {
        s.is_ball() && self.bow.is_none() && self.va == self.vb && libm::fabs(self.va) == FRAC_PI_2
    }
}

fn arc_advance(cf_z_dot: f64, ta: f64, tb: f64) -> f64 {
    (tb - ta) * if cf_z_dot > 0.0 { 1.0 } else { -1.0 }
}

/// Whether a co-edge of face `fi` is a section that is neither along the axis nor round it: a cross section (CUT-CROSS, SR1562)
/// or a sloped flat's ellipse (CUT-SLOPE, SR1626).
pub fn has_bow(b: &Brep, fi: u32) -> bool {
    let ball = b.faces[fi as usize].uv.and_then(|uv| Round::face(&b.faces[fi as usize].surface, &uv)).filter(Round::is_ball);
    b.face_loops(fi).any(|lp| {
        b.loops[lp as usize].coedges.iter().any(|&ce| ball.is_some_and(|s| Section::on_face(&b.edges[b.coedges[ce as usize].edge as usize].curve, &s).is_some()) || matches!(b.edges[b.coedges[ce as usize].edge as usize].curve, Curve::CylCyl(_) | Curve::Ellipse { .. } | Curve::Conic(_) | Curve::ConeCyl(_) | Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_)))
    })
}

/// CUT-CONE (SR1627): whether face `fi`'s region is read from its pieces rather than cells: one with a section, or a cut cone.
pub fn is_traced(b: &Brep, fi: u32) -> bool {
    has_bow(b, fi) || matches!(b.faces[fi as usize].surface, Surface::Cone { .. } | Surface::Torus { .. } | Surface::Sphere { .. }) && is_cut(b, fi)
}

/// Whether face `fi` is a cylinder or cone face cut by SR1559's road (its region is not its uv box).
pub fn is_cut(b: &Brep, fi: u32) -> bool {
    let f = &b.faces[fi as usize];
    let Some(rd) = f.uv.and_then(|uv| Round::face(&f.surface, &uv)) else { return false };
    let fr = rd.f;
    if has_bow(b, fi) {
        return true;
    }
    let mut all_circles = true;
    for lp in b.face_loops(fi) {
        for &ce in &b.loops[lp as usize].coedges {
            match &b.edges[b.coedges[ce as usize].edge as usize].curve {
                c if rd.rung(c) => all_circles = false,
                Curve::Circle { .. } => {}
                _ => return false,
            }
        }
    }
    if all_circles {
        return false;
    }
    if !f.inner.is_empty() {
        return true;
    }
    // The outer loop's directions in (u, v), each a unit step; a turn is the cross of consecutive steps.
    let mut dirs: Vec<(f64, f64)> = Vec::new();
    for &ce in &b.loops[f.outer as usize].coedges {
        let e = &b.edges[b.coedges[ce as usize].edge as usize];
        let (ta, tb) = b.coedge_range(ce);
        let d = match e.curve {
            ref c if rd.rung(c) => {
                let dv = if rd.m > 0.0 { let (a, z) = rd.rung_v(c, ta, tb); z - a } else { (e.curve.point(tb) - e.curve.point(ta)).dot(fr.z) };
                (0.0, if dv > 0.0 { 1.0 } else { -1.0 })
            }
            Curve::Circle { f: cf, .. } => {
                let adv = arc_advance(cf.z.dot(fr.z), ta, tb);
                (if adv > 0.0 { 1.0 } else { -1.0 }, 0.0)
            }
            _ => return false,
        };
        dirs.push(d);
    }
    let n = dirs.len();
    let (mut left, mut right) = (false, false);
    for i in 0..n {
        let (a, c) = (dirs[i], dirs[(i + 1) % n]);
        let t = a.0 * c.1 - a.1 * c.0;
        if t > 0.0 {
            left = true;
        } else if t < 0.0 {
            right = true;
        }
    }
    left && right
}

/// The loops of a cut cylinder or cone face unrolled into its (u, v), u in its box's frame (module doc).
pub fn unrolled(b: &Brep, fi: u32) -> Result<Vec<Vec<Piece>>, Refusal> {
    let f = &b.faces[fi as usize];
    let Some((rd, uv)) = f.uv.and_then(|uv| Round::face(&f.surface, &uv).map(|r| (r, uv))) else {
        return Err(Refusal::Unsupported("trimmed curved face"));
    };
    let fr = rd.f;
    let mut out = Vec::new();
    for lp in b.face_loops(fi) {
        let ces = &b.loops[lp as usize].coedges;
        // Per co-edge: (is arc, u advance, v at start, v at end, the u of an arc's midpoint, its start vertex's angle, the u
        // from its start to that midpoint, its cross section).
        let mut info: Vec<(bool, f64, f64, f64, f64, f64, f64, Option<Bow>)> = Vec::with_capacity(ces.len());
        for &ce in ces {
            let e = &b.edges[b.coedges[ce as usize].edge as usize];
            let (ta, tb) = b.coedge_range(ce);
            let z = |t: f64| if rd.m > 0.0 { rd.v_of(e.curve.point(t)) } else { (e.curve.point(t) - fr.o).dot(fr.z) };
            let (vs, _) = b.coedge_ends(ce);
            let (sx, sy, _) = fr.local(b.vertices[vs as usize].p);
            let mut ang = libm::atan2(sy, sx);
            // BALL-FACE-POLE (SR1933): between the edge that comes to a pole and the one that leaves it, the pole itself.
            if let Some(v) = rd.pole(b.vertices[vs as usize].p) {
                let k = ces.iter().position(|&x| x == ce).unwrap_or(0);
                let before = ces[(k + ces.len() - 1) % ces.len()];
                let at = |c: u32| {
                    let e = &b.edges[b.coedges[c as usize].edge as usize];
                    let (ta, tb) = b.coedge_range(c);
                    rd.rung(&e.curve).then(|| rd.rung_u(&e.curve, ta, tb))
                };
                let (Some(from), Some(to)) = (at(before), at(ce)) else { return Err(Refusal::Unsupported(BY_POLE)) };
                // A reversed face's loops run back, the region on their right.
                let adv = if f.reversed { -rd.round_pole(v, to, from) } else { rd.round_pole(v, from, to) };
                let um = uv.u0 + libm::fmod(libm::fmod(from + adv * 0.5 - uv.u0, TAU) + TAU, TAU);
                info.push((true, adv, v, v, um, from, adv * 0.5, None));
            }
            if rd.is_ball() && rd.rung(&e.curve) {
                ang = rd.rung_u(&e.curve, ta, tb);
            }
            match e.curve {
                ref c if rd.rung(c) => {
                    let (va, vb) = if rd.m > 0.0 { rd.rung_v(c, ta, tb) } else { (z(ta), z(tb)) };
                    info.push((false, 0.0, va, vb, 0.0, ang, 0.0, None));
                }
                Curve::Circle { .. } | Curve::CylCyl(_) | Curve::Ellipse { .. } | Curve::Conic(_) | Curve::ConeCyl(_) | Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_) => {
                    let bow = Section::on_face(&e.curve, &rd).map(|c| c.own(&rd, ta, tb));
                    let tm = bow.map_or((ta + tb) * 0.5, |w| (w.ta + w.tb) * 0.5);
                    let (x, y, _) = fr.local(bow.map_or_else(|| e.curve.point(tm), |w| w.c.point(tm)));
                    let mut um = libm::atan2(y, x);
                    while um < uv.u0 {
                        um += TAU;
                    }
                    while um >= uv.u0 + TAU {
                        um -= TAU;
                    }
                    match &e.curve {
                        Curve::Circle { f: cf, r } if bow.is_none() => {
                            let v = if rd.is_ball() { rd.level_v(cf, *r) } else if rd.m > 0.0 { z(tm) } else { (cf.o - fr.o).dot(fr.z) };
                            let adv = arc_advance(cf.z.dot(fr.z), ta, tb);
                            // A reversed face's loops run back, the region on their right.
                            let v = rd.ring_v(v, if f.reversed { -adv } else { adv });
                            info.push((true, adv, v, v, um, ang, adv * 0.5, None));
                        }
                        _ => {
                            let Some(w) = bow else { continue };
                            let on = w.c.on(&fr);
                            let (va, vb) = if rd.whole { (rd.bow_v(&w, w.ta), rd.bow_v(&w, w.tb)) } else { (z(ta), z(tb)) };
                            info.push((true, on.du(w.ta, w.tb), va, vb, um, ang, on.du(w.ta, tm), bow));
                        }
                    }
                }
                _ => return Err(Refusal::Unsupported("trimmed curved face")),
            }
        }
        let Some(j) = info.iter().position(|x| x.0) else {
            return Err(Refusal::BadRef { what: "cut cylinder loop with no arc" });
        };
        let total: f64 = info.iter().map(|x| x.1).sum();
        if libm::fabs(total) > PI {
            return Err(Refusal::Unsupported(WINDS));
        }
        let n = info.len();
        let mut row = alloc::vec![Piece { ua: 0.0, va: 0.0, ub: 0.0, vb: 0.0, bow: None }; n];
        // One u per generator, exactly: a line's u is its start vertex's angle at the turn nearest the accumulated
        // walk (which only picks the turn); a line after a line keeps it; an arc's ends are its neighbouring lines' u,
        // or a vertex's own angle between two arcs. The walk starts at a line after an arc, so the loop closes on the
        // value it started from (an accumulated walk drifts by rounding, and two vertices of one generator differ in
        // their last bits: either would open a sliver slab with an odd crossing count).
        let near = |ang: f64, at: f64| ang + TAU * libm::round((at - ang) / TAU);
        let mut approx = alloc::vec![0.0; n];
        let mut u = info[j].4 - info[j].6;
        for k in 0..n {
            let i = (j + k) % n;
            approx[i] = u;
            u += info[i].1;
        }
        let s0 = (0..n).find(|&i| !info[i].0 && info[(i + n - 1) % n].0).unwrap_or(j);
        let mut su = alloc::vec![0.0; n];
        for k in 0..n {
            let i = (s0 + k) % n;
            let prev = (i + n - 1) % n;
            su[i] = if k > 0 && !info[prev].0 { su[prev] } else { near(info[i].5, approx[i]) };
        }
        for i in 0..n {
            let (arc, _, va, vb, _, _, _, bow) = info[i];
            let ub = if arc { su[(i + 1) % n] } else { su[i] };
            row[i] = Piece { ua: su[i], va, ub, vb, bow };
        }
        out.push(row);
    }
    Ok(out)
}

/// The u-slab decomposition of unrolled loops (module doc), in slab order then v.
pub fn cells_of(loops: &[Vec<Piece>]) -> Result<Vec<UvBox>, Refusal> {
    let mut us: Vec<f64> = loops.iter().flatten().flat_map(|p| [p.ua, p.ub]).collect();
    us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    us.dedup();
    let mut cells = Vec::new();
    for w in us.windows(2) {
        let (a, c) = (w[0], w[1]);
        let um = (a + c) * 0.5;
        let mut vs: Vec<f64> = loops
            .iter()
            .flatten()
            .filter(|p| p.va == p.vb && p.ua.min(p.ub) < um && um < p.ua.max(p.ub))
            .map(|p| p.va)
            .collect();
        if vs.len() % 2 != 0 {
            return Err(Refusal::BadRef { what: "cut cylinder loops bound no region" });
        }
        vs.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
        for p in vs.chunks(2) {
            cells.push(UvBox { u0: a, u1: c, v0: p[0], v1: p[1] });
        }
    }
    Ok(cells)
}

/// The region of curved face `fi` (module doc); a face with no uv box is refused as before.
pub fn uv_region(b: &Brep, fi: u32) -> Result<Region, Refusal> {
    let uv = b.faces[fi as usize].uv.ok_or(Refusal::Unsupported("trimmed curved face"))?;
    if !is_cut(b, fi) {
        return Ok(Region::Box(uv));
    }
    let loops = unrolled(b, fi)?;
    Ok(if is_traced(b, fi) { Region::Traced(loops) } else { Region::Cells(cells_of(&loops)?) })
}

/// RIM-AFTER-CUT (SR1691): how far along the axis from its rim at `v` cylinder or cone face `fi` is whole round: to the nearest of its other edges
/// (a hole's mouth, a keyway's end), the far rim when nothing cuts it.
pub fn whole_from(b: &Brep, fi: u32, v: f64, tol: Tol) -> Result<f64, Refusal> {
    let f = &b.faces[fi as usize];
    let (Some(Round { f: fr, .. }), Some(uv)) = (Round::of(&f.surface), f.uv) else { return Err(Refusal::Unsupported("trimmed curved face")) };
    if !is_cut(b, fi) {
        return Ok(uv.v1 - uv.v0);
    }
    let mut room = f64::INFINITY;
    for p in unrolled(b, fi)?.iter().flatten() {
        let (lo, hi) = match p.bow {
            Some(w) => w.c.on(&fr).v_range(w.ta.min(w.tb), w.ta.max(w.tb)),
            None => (p.va.min(p.vb), p.va.max(p.vb)),
        };
        // The rim itself, and the seam that runs from it (whose other end counts).
        let (near, far) = if libm::fabs(lo - v) <= libm::fabs(hi - v) { (libm::fabs(lo - v), libm::fabs(hi - v)) } else { (libm::fabs(hi - v), libm::fabs(lo - v)) };
        let d = if near > tol.lin { near } else { far };
        if d > tol.lin {
            room = room.min(d);
        }
    }
    Ok(room)
}

/// COLLAR-OVER-CUT (SR1726): whether cut face `fi` holds the whole line of absolute angle `u` from `v0` to `v1` (its ends may lie on the
/// face's edges). A line that runs through a joint of its loops is not said to.
pub fn whole_along(b: &Brep, fi: u32, u: f64, v0: f64, v1: f64, tol: Tol) -> bool {
    let (Some(uv), Ok(loops)) = (b.faces[fi as usize].uv, unrolled(b, fi)) else { return false };
    let fr = b.faces[fi as usize].surface.frame();
    let u = uv.u0 + libm::fmod(libm::fmod(u - uv.u0, TAU) + TAU, TAU);
    let joint = loops.iter().flatten().any(|p| p.bow.is_some() && libm::fabs(libm::remainder(p.ua - u, TAU)) <= tol.ang);
    let vs = crossings(&loops, fr, u);
    let mid = (v0 + v1) * 0.5;
    !joint && vs.iter().all(|v| *v <= v0 + tol.lin || *v >= v1 - tol.lin) && vs.iter().filter(|v| **v > mid).count() % 2 == 1
}

/// BALL-FACE-POLE (SR1933): whether ball face box `uv` may be walked: at each end it keeps Tol.lin clear of the pole there, or a vertex among `ends` is that pole.
pub fn poles_held(s: &Round, uv: &UvBox, ends: &[Vec3], tol: Tol) -> bool {
    [uv.v0, uv.v1].iter().all(|&v| s.at(v) > tol.lin || ends.iter().any(|&p| s.pole(p).is_some_and(|w| w * v > 0.0)))
}

/// The bounding box of unrolled loops on a face of frame `fr`.
pub fn bounds(loops: &[Vec<Piece>], fr: &Frame) -> UvBox {
    let mut bx = UvBox { u0: f64::INFINITY, u1: f64::NEG_INFINITY, v0: f64::INFINITY, v1: f64::NEG_INFINITY };
    for p in loops.iter().flatten() {
        bx.u0 = bx.u0.min(p.ua.min(p.ub));
        bx.u1 = bx.u1.max(p.ua.max(p.ub));
        bx.v0 = bx.v0.min(p.va.min(p.vb));
        bx.v1 = bx.v1.max(p.va.max(p.vb));
        if let Some(w) = p.bow {
            let (lo, hi) = (w.ta.min(w.tb), w.ta.max(w.tb));
            let on = w.c.on(fr);
            let (v0, v1) = on.v_range(lo, hi);
            (bx.v0, bx.v1) = (bx.v0.min(v0), bx.v1.max(v1));
            for t in on.turns() {
                let t = lo + libm::fmod(libm::fmod(t - lo, TAU) + TAU, TAU);
                if t < hi {
                    let u = p.ua + on.du(w.ta, t);
                    (bx.u0, bx.u1) = (bx.u0.min(u), bx.u1.max(u));
                }
            }
        }
    }
    bx
}

/// CUT-CROSS (SR1562): the v of every crossing of the loops with the line of constant `u`, sorted. A piece takes its start
/// and not its end, so a crossing at a joint counts once; the caller keeps `u` off the joints ([`clear_u`]).
fn crossings(loops: &[Vec<Piece>], fr: &Frame, u: f64) -> Vec<f64> {
    let mut vs: Vec<f64> = Vec::new();
    for p in loops.iter().flatten() {
        match p.bow {
            Some(w) => {
                // The curve knows angles, not turns: the crossing counts where its own u is this turn's.
                let on = w.c.on(fr);
                for (t, v) in on.cross_u(w.ta, w.tb, u) {
                    if libm::fabs(p.ua + on.du(w.ta, t) - u) < PI {
                        vs.push(v);
                    }
                }
            }
            None if p.va == p.vb && p.ua.min(p.ub) <= u && u < p.ua.max(p.ub) => vs.push(p.va),
            None => {}
        }
    }
    vs.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
    vs
}

/// A u within `reach` of `u` whose line meets no joint and touches no curve where it turns back; `None` when every one tried
/// does. A point more than `reach` (as a length) from every piece keeps its side of all of them over that move.
fn clear_u(loops: &[Vec<Piece>], fr: &Frame, u: f64, reach: f64) -> Option<f64> {
    let mut bad: Vec<f64> = Vec::new();
    for p in loops.iter().flatten() {
        bad.push(p.ua);
        bad.push(p.ub);
        if let Some(w) = p.bow {
            let on = w.c.on(fr);
            bad.extend(on.turns().into_iter().map(|t| p.ua + on.du(w.ta, t)));
        }
    }
    let off = |x: f64| bad.iter().map(|b| libm::fabs(libm::remainder(x - b, TAU))).fold(f64::INFINITY, f64::min);
    [0.0, 0.5, -0.5, 0.25, -0.25, 0.75, -0.75].iter().map(|k| u + k * reach).find(|&x| off(x) > reach / 32.0)
}

/// CUT-CROSS (SR1562): whether (u, v), a point farther than `tol.lin` from every piece, lies in the region the loops bound:
/// the exact crossings above it, counted. `None` when no line near it is clear of the joints.
pub fn holds(loops: &[Vec<Piece>], s: &Round, u: f64, v: f64, tol: Tol) -> Option<bool> {
    let x = clear_u(loops, &s.f, u, tol.lin / s.at(v) * 0.5)?;
    Some(crossings(loops, &s.f, x).iter().filter(|&&c| c > v).count() % 2 == 1)
}

/// CUT-CROSS (SR1562): whether one placed cycle holds (u, v); a point on it (within Tol) is not inside.
pub fn cycle_holds(cycle: &[Piece], s: &Round, u: f64, v: f64, tol: Tol) -> Result<bool, Refusal> {
    if cycle.iter().any(|p| piece_dist(p, s, u, v) <= tol.lin) {
        return Ok(false);
    }
    holds(&[cycle.to_vec()], s, u, v, tol).ok_or(Refusal::Undecidable)
}

/// CUT-CROSS (SR1562): the signed area of a cycle in (u, v), positive when it runs with the region on its left.
pub fn signed_area(cycle: &[Piece], fr: &Frame) -> f64 {
    let mut a = 0.0;
    for p in cycle {
        match p.bow {
            Some(w) => {
                let on = w.c.on(fr);
                for (t0, t1) in w.c.pieces(w.ta, w.tb) {
                    for (t, wt) in nodes16(t0, t1) {
                        a -= wt * on.v(t) * on.speed(t).0;
                    }
                }
            }
            None => a -= p.va * (p.ub - p.ua),
        }
    }
    a
}

/// No point of a cut round face is clear of its edges by twice the tolerance (LEDGER SR1814): none is taken, so nothing is decided from an edge.
pub const TOO_THIN: &str = "the cut leaves a strip of a round face thinner than the program can tell from its edge; move the cut a little, one way or the other";

/// CUT-CROSS (SR1562): a point inside the region: the middle of the longest inside stretch over 31 lines of constant u
/// across its bounding box, clear of the joints and of every edge; [`TOO_THIN`] where there is none.
pub fn sample(loops: &[Vec<Piece>], s: &Round, tol: Tol) -> Result<(f64, f64), Refusal> {
    let fr = &s.f;
    let bx = bounds(loops, fr);
    // BALL-FACE-POLE (SR1933): a face that comes to its pole has no least radius: a thousandth of its largest is asked instead, and each point is
    // held clear of every edge below.
    let r = if s.is_ball() { s.slim(&bx).max(1e-3 * s.wide(&bx)) } else { s.slim(&bx) };
    let mut best: Option<(f64, f64, f64)> = None;
    for i in 1..32 {
        let Some(u) = clear_u(loops, fr, bx.u0 + (bx.u1 - bx.u0) * i as f64 / 32.0, tol.lin / r) else { continue };
        let vs = crossings(loops, fr, u);
        if vs.len() % 2 != 0 {
            return Err(Refusal::BadRef { what: "cut cylinder loops bound no region" });
        }
        for p in vs.chunks(2) {
            // SAWN-IN-HALF (LEDGER SR1814): a line laid on an edge that runs along it steps off its joints and not off the edge: only a point clear of every edge.
            let v = (p[0] + p[1]) * 0.5;
            if best.map_or(true, |b| p[1] - p[0] > b.2) && !loops.iter().flatten().any(|q| piece_dist(q, s, u, v) <= 2.0 * tol.lin) {
                best = Some((u, v, p[1] - p[0]));
            }
        }
    }
    match best {
        Some((u, v, w)) if w * if s.m > 0.0 { s.m } else { 1.0 } > 2.0 * tol.lin => Ok((u, v)),
        _ => Err(Refusal::Unsupported(TOO_THIN)),
    }
}

/// The distance, in millimetres on the surface, from (u, v) to an unrolled piece (on a cone exact to second order in it, and it is
/// asked within Tol).
pub fn piece_dist(p: &Piece, s: &Round, u: f64, v: f64) -> f64 {
    let (fr, r, slant) = (&s.f, s.at(v), s.slant());
    if let Some(w) = p.bow {
        // In space, on the exact curve: the turn does not matter.
        let q = if s.m > 0.0 { s.point(u, v) } else { fr.o + (fr.x * libm::cos(u) + fr.y * libm::sin(u)) * r + fr.z * v };
        return w.c.arc_dist(w.ta.min(w.tb), w.ta.max(w.tb), q);
    }
    if p.ua == p.ub {
        let (lo, hi) = (p.va.min(p.vb), p.va.max(p.vb));
        let dv = if v >= lo && v <= hi { 0.0 } else { s.apart(v, lo).min(s.apart(v, hi)) };
        libm::hypot((u - p.ua) * r, dv * slant)
    } else {
        let (lo, hi) = (p.ua.min(p.ub), p.ua.max(p.ub));
        let du = if u < lo { lo - u } else if u > hi { u - hi } else { 0.0 };
        libm::hypot(du * r, s.apart(v, p.va) * slant)
    }
}
