//! CHARTER: Vug (CODEX §2, 3D) — shared-core: volmesh_core's exact boundary for the general road (VUGVOLGENERAL,
//! LEDGER SR1341).
//!
//! The surface the general mesh conforms to, built from the brep FIRST, so its sharp features are exact by construction:
//! 1. The body read: one solid, every face a plane or a uv-rectangle on a cylinder, cone or ring torus (MESH-QUADRIC,
//!    SR1522: a patch clear of the axis whose distance from it changes by at most `MAX_PATCH_RHO_RATIO`) or a sphere
//!    patch reaching at most one pole (VOLMESH-SPHERE, SR1566: every node of it lies on one sphere, so a face triangle is
//!    a Delaunay face only if it is Delaunay ON the sphere, which the stereographic picture gives exactly: `Dom::Stereo`;
//!    a band clear of both poles is the conformal strip a cone is), every edge a line, a circle, the crossing of two round
//!    faces (CROSS-MESH, SR1604) or the ellipse, parabola or hyperbola a flat leaves on a cylinder or a cone (CONIC-MESH,
//!    SR1673), every edge's two faces meeting at an angle between their half-planes of at least `MIN_EDGE_DIHEDRAL_DEG`, every face
//!    corner at least `MIN_GENERAL_CORNER_DEG` (SR1570); each refused by name, naming the brep entity.
//!    A cone patch that reaches its tip (DRILL-POINT, SR1675) goes as a sphere's cap does, in a picture from the tip: `Dom::Tip`.
//! 2. The 3D size field `Field3`: the far field, per-face sizes by brep Name, the curvature rule on every cylinder face
//!    and circle edge, the restart point sources general.rs adds; h(x) = min(h_far, min over sources (h_s + (grade - 1)
//!    d(x, source))), d to a face max(its surface distance, its box distance) (never coarser than asked).
//! 3. Edge CHAINS: every brep edge divided by size.rs's boundary rule (`cumulative` / `count` / `invert`), node
//!    positions `curve.point(t)`, ends the brep vertices: one chain per edge, shared by its faces.
//! 4. FACE meshes by cdt.rs's `refine` (Ruppert, MIN_ANGLE_DEG) in each face's own 2D domain: a plane in its face frame
//!    (classify.rs's convention: z the outward normal, the outer loop counter-clockwise), a cylinder unrolled
//!    isometrically to (sigma r u, v) (sigma = -1 on a reversed face, so every loop has the material on its left);
//!    CROSS-MESH (SR1604): an edge where two round faces cross is a curve in both unrolled faces, a segment whose parameter
//!    is the edge's own and whose points are the curve's exactly (`profile::Warp::Cross`), so its splits stay dyadic;
//!    CONIC-MESH (SR1673): a flat's edge the same on a cylinder or a cone (brep_core `Section` answers all three), and in the
//!    flat itself the curve's own points in its frame (`Warp::Flat`); its size read in pieces, its bend being far from even;
//!    MESH-QUADRIC (SR1522): a cone or torus the same way, (sigma rho u, s(v)) with rho the patch's distance from the
//!    axis at its middle v and s(v) its CONFORMAL coordinate (`s_of`: angles kept, so the empty-circle test the 3D
//!    conformity reads holds triangle by triangle), a cone's and a torus's faces then flipped to the Gabriel diagonal in
//!    3D (`gabriel`); a node is lifted by the surface's own (u, v). A
//!    boundary piece cdt.rs splits (always at its parametric midpoint) is read back as the dyadic midpoint in the edge's
//!    own parameter and added to the shared chain; every face is re-meshed until none splits a chain. VOLMESH-LIP
//!    (LEDGER SR1565): past `MAX_RECONCILE` reconciliations every face is meshed once more with the chains FROZEN (cdt.rs
//!    `refine_held`: no boundary piece splits), so the faces conform by construction; `SurfMesh::withheld` counts the
//!    pieces a split was withheld from, and general.rs holds such a mesh to `BAND_DIHEDRAL_DEG`. Why it does not settle by
//!    itself on a long face: cdt.rs refines in queue order from scratch each time, one new chain node renumbers what
//!    follows, and the face asks a new split further along (a 320 mm wall's floor: its splits walk the edge).

use crate::{cdt, mirror};
use crate::profile::{Curve as C2, Loops, Piece, Pieces, Seg, Warp};
use crate::size;
use crate::{Entity, MAX_ARC_STEP, MAX_PATCH_RHO_RATIO, MIN_EDGE_DIHEDRAL_DEG, MIN_GENERAL_CORNER_DEG, Refusal, SizeField, Tri2};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;
use brep_core::section::Section;
use brep_core::{Brep, Curve, Frame, Surface, UvBox};
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use geom_core::{Tol, Vec2, Vec3};
use sketch_core::EntityId;

/// A face's 2D domain.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Dom {
    /// The face frame: z the outward normal.
    Plane { f: Frame },
    /// MESH-QUADRIC (SR1522): (sigma rho u, s(v)) on a surface of revolution of frame f (a cylinder: rho its r, s = v).
    Rev { rho: f64, sigma: f64, surface: Surface },
    /// VOLMESH-SPHERE (SR1566): a sphere patch from the pole it reaches: the stereographic picture from the FAR pole, that
    /// pole's own the origin and unit scale there. Circles stay circles, so the 2D empty circle is the sphere's own and the
    /// face's Delaunay triangles are the 3D Delaunay's. `z` +1 when the pole reached is v = +pi/2, else -1; `turn` the sense of
    /// u seen with the material outward-facing (sigma z).
    Stereo { f: Frame, r: f64, z: f64, turn: f64 },
    /// DRILL-POINT (LEDGER SR1675): a cone patch that reaches its tip, pictured from the tip: a point at slant distance s from it
    /// goes to radius c s^e, e = sqrt(1 + k^2) / |k|, at its own u: conformal but at the tip itself, where the picture is only a point.
    /// `c` makes it true to length at the rim; `turn` the sense of u with the material outward-facing; `tip` the tip's v.
    Tip { surface: Surface, c: f64, e: f64, turn: f64, tip: f64 },
}

/// DRILL-POINT (SR1675): (the tip's v, the slant per unit of v, the exponent) of a cone whose patch reaches its tip within `tol`.
pub(crate) fn tip_of(surface: &Surface, uv: &UvBox, tol: Tol) -> Option<(f64, f64, f64)> {
    let Surface::Cone { r0, k, .. } = *surface else { return None };
    if rho_range(surface, uv).0 > tol.lin {
        return None;
    }
    let l = libm::sqrt(1.0 + k * k);
    Some((-r0 / k, l, l / libm::fabs(k)))
}

/// VOLMESH-SPHERE (SR1566): how a sphere patch is unrolled, or None (refused): clear of both poles within
/// `MAX_PATCH_RHO_RATIO` the conformal strip (`s_of`: Mercator); else the stereographic picture from the pole it reaches,
/// or lies nearer, out to `MAX_CAP_DEG` from it; a patch reaching both poles has no such picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SphereRoad {
    Strip,
    Cap { z: f64 },
}

pub(crate) fn sphere_road(surface: &Surface, uv: &UvBox, tol: Tol) -> Option<SphereRoad> {
    let (lo, hi) = rho_range(surface, uv);
    if lo > tol.lin && hi <= MAX_PATCH_RHO_RATIO * lo {
        return Some(SphereRoad::Strip);
    }
    let z = if uv.v0 + uv.v1 >= 0.0 { 1.0 } else { -1.0 };
    let far = if z > 0.0 { FRAC_PI_2 - uv.v0 } else { FRAC_PI_2 + uv.v1 };
    (far <= crate::MAX_CAP_DEG.to_radians() + tol.ang).then_some(SphereRoad::Cap { z })
}

/// VOLMESH-SPHERE (SR1566): a box holding a sphere patch (its edges need not: a band's bulge between them does not show).
pub(crate) fn sphere_box(surface: &Surface, uv: &UvBox) -> (Vec3, Vec3) {
    const N: usize = 32;
    let r = match *surface {
        Surface::Sphere { r, .. } => r,
        _ => 0.0,
    };
    let mut lo = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut hi = -lo;
    for i in 0..=N {
        for j in 0..=N {
            let p = surface.point(uv.u0 + (uv.u1 - uv.u0) * i as f64 / N as f64, uv.v0 + (uv.v1 - uv.v0) * j as f64 / N as f64);
            lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
    }
    // Between samples at most half a step in each angle: r (1 - cos of the two together).
    let step = 0.5 * ((uv.u1 - uv.u0).max(uv.v1 - uv.v0)) / N as f64;
    let pad = r * (1.0 - libm::cos(2.0 * step));
    let v = Vec3::new(pad, pad, pad);
    (lo - v, hi + v)
}

/// MESH-QUADRIC (SR1522): the patch's second 2D coordinate at v, and its inverse: the CONFORMAL (isothermal) coordinate
/// rho_ref int ds / rho of a surface of revolution, so the unrolled domain keeps every angle and, triangle by triangle, the
/// empty-circle test the 3D Delaunay conformity (general.rs step 5) reads: a cone's rho_ref sqrt(1 + k^2) / k ln(rho /
/// rho_ref), a torus's rho_ref 2 m / sqrt(R^2 - m^2) atan(sqrt((R - m) / (R + m)) tan(v / 2)) continued by its period.
/// The cylinder's is v itself (rho constant), so its unrolled domain is the one it always was, bit for bit. Measured
/// against the length along the meridian (tests/quadric.rs, the stepped shaft at 2 pieces per quarter turn, dev profile):
/// 6 rounds and 44.4 s here, 8 rounds and 77.6 s there (each restart a tiling failure or a curved element inverted at a
/// solver point, cured by the next round's sizes).
pub(crate) fn s_of(surface: &Surface, rho_ref: f64, v: f64) -> f64 {
    match *surface {
        Surface::Cone { r0, k, .. } => rho_ref * libm::sqrt(1.0 + k * k) / k * libm::log((r0 + k * v) / rho_ref),
        Surface::Torus { major, minor, .. } => {
            let (c, a) = torus_w(major, minor);
            let p = TAU * minor / libm::sqrt(major * major - minor * minor);
            let n = libm::round(v / TAU);
            let v0 = v - TAU * n;
            let w = if libm::fabs(v0) >= PI { libm::copysign(0.5 * p, v0) } else { c * libm::atan(a * libm::tan(0.5 * v0)) };
            rho_ref * (w + p * n)
        }
        Surface::Sphere { .. } => rho_ref * libm::atanh(libm::sin(v)),
        _ => v,
    }
}

/// CONIC-MESH (SR1673): ds / dv of [`s_of`] on a cylinder or cone, the faces a cut's curved edge bounds.
pub(crate) fn ds_of(surface: &Surface, rho_ref: f64, v: f64) -> f64 {
    match *surface {
        Surface::Cone { r0, k, .. } => rho_ref * libm::sqrt(1.0 + k * k) / (r0 + k * v),
        _ => 1.0,
    }
}

/// CONIC-MESH (SR1673): the point, tangent and second derivative of a cut's curved edge at `t`.
pub(crate) fn section_at(c: &Section, t: f64) -> (Vec3, Vec3, Vec3) {
    match c {
        Section::Cross(c) => c.eval(t),
        Section::Cone(c) => c.eval(t),
        // CUT-TORUS (SR1721), SPOKE (SR1755): their edges are refused at the body read (`check_body`; owed RING-EDGE-MESH, SR1725). The first's
        // second derivative by differences.
        Section::Ring(c) => {
            const E: f64 = 1e-4;
            let (p, d) = c.eval(t);
            (p, d, (c.eval(t + E).1 - c.eval(t - E).1) / (2.0 * E))
        }
        Section::Spoke(c) => c.eval(t),
        Section::Lean(c) => c.eval(t), // SLANTED-ROUND (SR1813): refused with them.
        Section::Taper(c) => c.eval(t),
        // CUT-BALL-FACE (SR1930): a circle. Such a face is refused at the body read too, and [`Section::of`] never hands one over.
        Section::Ball(c) => {
            let (x, y) = (c.f.x * c.r, c.f.y * c.r);
            let (cos, sin) = (libm::cos(t), libm::sin(t));
            (c.f.o + x * cos + y * sin, y * cos - x * sin, -(x * cos) - y * sin)
        }
        Section::Flat(o) => {
            let (x, y) = (o.f.x * o.a, o.f.y * o.b);
            let (cos, sin) = (libm::cos(t), libm::sin(t));
            (o.point(t), y * cos - x * sin, -(x * cos) - y * sin)
        }
    }
}

fn v_of(surface: &Surface, rho_ref: f64, s: f64) -> f64 {
    match *surface {
        Surface::Cone { r0, k, .. } => (rho_ref * libm::exp(s / rho_ref * k / libm::sqrt(1.0 + k * k)) - r0) / k,
        Surface::Torus { major, minor, .. } => {
            let (c, a) = torus_w(major, minor);
            let p = TAU * minor / libm::sqrt(major * major - minor * minor);
            let w = s / rho_ref;
            let n = libm::round(w / p);
            let w0 = w - p * n;
            2.0 * libm::atan(libm::tan(w0 / c) / a) + TAU * n
        }
        Surface::Sphere { .. } => libm::asin(libm::tanh(s / rho_ref)),
        _ => s,
    }
}

/// The torus's isothermal constants: 2 m / sqrt(R^2 - m^2) and sqrt((R - m) / (R + m)) (R > m: a ring torus, checked
/// at the body read).
fn torus_w(major: f64, minor: f64) -> (f64, f64) {
    (2.0 * minor / libm::sqrt(major * major - minor * minor), libm::sqrt((major - minor) / (major + minor)))
}

/// MESH-QUADRIC (SR1522): the distance from the axis at v, and its smallest and largest over a uv box's v range
/// (endpoints and the interior extrema: a torus's outer and inner circles).
fn rho_at(surface: &Surface, v: f64) -> f64 {
    match *surface {
        Surface::Cylinder { r, .. } => r,
        Surface::Cone { r0, k, .. } => r0 + k * v,
        Surface::Sphere { r, .. } => r * libm::cos(v),
        Surface::Torus { major, minor, .. } => major + minor * libm::cos(v),
        Surface::Plane { .. } => 0.0,
    }
}

pub(crate) fn rho_range(surface: &Surface, uv: &UvBox) -> (f64, f64) {
    let mut vs = alloc::vec![uv.v0, uv.v1];
    for k in -2..=2 {
        let c = PI * k as f64;
        if c > uv.v0 && c < uv.v1 {
            vs.push(c);
        }
    }
    let r: Vec<f64> = vs.iter().map(|&v| rho_at(surface, v)).collect();
    (r.iter().copied().fold(f64::INFINITY, f64::min), r.iter().copied().fold(f64::NEG_INFINITY, f64::max))
}

/// The domain's rho: the cylinder's r exactly, else the distance from the axis at the box's middle v.
fn rho_ref(surface: &Surface, uv: &UvBox) -> f64 {
    match *surface {
        Surface::Cylinder { r, .. } => r,
        _ => rho_at(surface, 0.5 * (uv.v0 + uv.v1)),
    }
}

/// DRILL-POINT (SR1675): dv per unit of slant distance away from a cone's tip, signed.
fn away(surface: &Surface) -> f64 {
    match *surface {
        Surface::Cone { k, .. } => libm::copysign(1.0 / libm::sqrt(1.0 + k * k), k),
        _ => 0.0,
    }
}

impl Dom {
    pub fn lift(&self, q: Vec2) -> Vec3 {
        match *self {
            Dom::Plane { f } => f.o + f.x * q.x + f.y * q.y,
            Dom::Rev { rho, sigma, surface, .. } => surface.point(q.x / (sigma * rho), v_of(&surface, rho, q.y)),
            Dom::Tip { surface, c, e, turn, tip } => {
                let s = libm::pow(q.mag() / c, 1.0 / e);
                surface.point(turn * libm::atan2(q.y, q.x), tip + away(&surface) * s)
            }
            Dom::Stereo { f, r, z, turn } => {
                let k = 1.0 / self.scale(q);
                f.o + f.x * (k * q.x) + f.y * (k * turn * q.y) + f.z * (z * r * (2.0 * k - 1.0))
            }
        }
    }
    /// The domain's length over the surface's at `q` (the size field is asked in the domain): 1, but the stereographic
    /// picture's 1 + |q|^2 / (4 r^2).
    fn scale(&self, q: Vec2) -> f64 {
        match *self {
            Dom::Stereo { r, .. } => 1.0 + q.mag_sq() / (4.0 * r * r),
            Dom::Tip { c, e, .. } => c * e * libm::pow(q.mag() / c, 1.0 - 1.0 / e),
            _ => 1.0,
        }
    }
    fn to2(&self, p: Vec3) -> Vec2 {
        match *self {
            Dom::Plane { f } => {
                let d = p - f.o;
                Vec2::new(d.dot(f.x), d.dot(f.y))
            }
            Dom::Rev { rho, surface, .. } => Vec2::new(0.0, s_of(&surface, rho, surface.uv_raw(p).1)),
            Dom::Tip { surface, c, e, turn, tip } => {
                let (a, b, _) = surface.frame().local(p);
                let rho = libm::hypot(a, b);
                let w = c * libm::pow(libm::fabs(surface.uv_raw(p).1 - tip) / libm::fabs(away(&surface)), e);
                if rho > 0.0 { Vec2::new(a, turn * b) * (w / rho) } else { Vec2::ZERO }
            }
            Dom::Stereo { f, r, z, turn } => {
                let (a, b, c) = f.local(p);
                Vec2::new(a, turn * b) * (2.0 * r / (r + z * c))
            }
        }
    }
}

/// One co-edge in its face's 2D domain: the brep edge, its traversal range (ta -> tb, edge parameters), and the map
/// between the edge parameter te and the 2D segment's parameter t2.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CoMap {
    pub edge: u32,
    /// Its brep vertices, in traversal order.
    v: (u32, u32),
    ta: f64,
    tb: f64,
    /// None: a 2D line, t2 the fraction 0..1 along the traversal; Some((start, s)): a 2D arc, t2 = start + (te - ta) s.
    arc: Option<(f64, f64)>,
}

impl CoMap {
    pub fn t2(&self, te: f64) -> f64 {
        match self.arc {
            None => (te - self.ta) / (self.tb - self.ta),
            Some((start, s)) => start + (te - self.ta) * s,
        }
    }
    /// Whether the face runs the edge from its start to its end.
    pub fn forward(&self) -> bool {
        self.ta < self.tb
    }
    fn te(&self, t2: f64) -> f64 {
        match self.arc {
            None => self.ta + t2 * (self.tb - self.ta),
            Some((start, s)) => self.ta + (t2 - start) / s,
        }
    }
}

pub(crate) struct FaceDom {
    pub dom: Dom,
    pub loops: Loops,
    pub maps: Vec<Vec<CoMap>>,
}

/// DRILL-POINT (SR1675): the size asked at a cone's tip over its rim's. CHOSEN from four tried (evidence sr1675.md): with none two of the
/// five cones at 2 a quarter turn needed nodes moved off their rim, at 0.35 one kept a folded element, at 0.25 one did not settle.
const TIP_SHARE: f64 = 0.5;

/// CROSS-SHARP (LEDGER SR1713): where on a pointed cone whose rim is mirrored (mirror.rs) the curvature rule is asked once more, on the circle
/// this part of the way from the tip. The restarts such a rim used to take left points there; without them one element spanned 90 degrees of
/// the cone half way up. CHOSEN from 0.4, 0.5 and 0.6 on a cone r 5, 9 high, 2 a quarter turn, under its own weight: 1.9, 2.3 and 2.1 % off the
/// finest mesh's energy; 4.6 without, 2.0 before the mirrored row.
const RING_AT: f64 = 0.4;

/// CONIC-MESH (SR1673): the pieces an ellipse's or a conic's turn is read in (`resolve`).
const CONIC_PARTS: usize = 8;

/// A geometric size source.
#[derive(Clone, Copy, Debug)]
enum Src {
    Face { surface: Surface, lo: Vec3, hi: Vec3 },
    Circle { f: Frame, r: f64, lo: Vec3, hi: Vec3 },
    /// CROSS-MESH (SR1604), CONIC-MESH (SR1673): an arc of a cut's curved edge.
    Cross { c: Section, t0: f64, t1: f64, lo: Vec3, hi: Vec3 },
}

fn box_dist(x: Vec3, lo: Vec3, hi: Vec3) -> f64 {
    let d = |v: f64, a: f64, b: f64| if v < a { a - v } else if v > b { v - b } else { 0.0 };
    let (dx, dy, dz) = (d(x.x, lo.x, hi.x), d(x.y, lo.y, hi.y), d(x.z, lo.z, hi.z));
    libm::sqrt(dx * dx + dy * dy + dz * dz)
}

impl Src {
    fn dist(&self, x: Vec3) -> f64 {
        match *self {
            Src::Face { surface, lo, hi } => surface.distance(x).max(box_dist(x, lo, hi)),
            Src::Circle { f, r, lo, hi } => {
                let (a, b, c) = f.local(x);
                let rho = libm::hypot(a, b);
                libm::hypot(rho - r, c).max(box_dist(x, lo, hi))
            }
            Src::Cross { c: Section::Cross(c), lo, hi, .. } => c.dist(x).max(box_dist(x, lo, hi)),
            Src::Cross { c, t0, t1, lo, hi } => c.arc_dist(t0, t1, x).max(box_dist(x, lo, hi)),
        }
    }
}

/// The 3D size field of the general road.
#[derive(Clone, Debug)]
pub(crate) struct Field3 {
    pub h_far: f64,
    pub beta: f64,
    pub quarter: Option<u32>,
    src: Vec<(Src, f64)>,
    /// Restart point sources (position, size), bucketed in cubic cells of side `cell` (the far field).
    pts: BTreeMap<[i64; 3], Vec<(Vec3, f64)>>,
    cell: f64,
    /// The smallest restart size (infinity with none).
    pts_min: f64,
    /// The smallest size any source asks for (and the far field).
    pub min: f64,
}

impl Field3 {
    pub fn at(&self, x: Vec3) -> f64 {
        let mut h = self.h_far;
        for (s, hs) in &self.src {
            let v = hs + self.beta * s.dist(x);
            if v < h {
                h = v;
            }
        }
        if self.pts.is_empty() {
            return h;
        }
        // Rings of cells outward from x's: a source in ring r is at least (r - 1) cells away, so once
        // pts_min + beta (r - 1) cell reaches h no further ring can lower it (the same minimum, found exactly).
        let k = self.key(x);
        for r in 0i64..1_000_000 {
            if self.pts_min + self.beta * ((r - 1).max(0) as f64) * self.cell >= h {
                break;
            }
            for i in -r..=r {
                for j in -r..=r {
                    for l in -r..=r {
                        if i.abs().max(j.abs()).max(l.abs()) != r {
                            continue;
                        }
                        if let Some(v) = self.pts.get(&[k[0] + i, k[1] + j, k[2] + l]) {
                            for (p, hs) in v {
                                let w = hs + self.beta * (x - *p).mag();
                                if w < h {
                                    h = w;
                                }
                            }
                        }
                    }
                }
            }
        }
        h
    }
    fn key(&self, p: Vec3) -> [i64; 3] {
        let k = |v: f64| libm::floor(v / self.cell) as i64;
        [k(p.x), k(p.y), k(p.z)]
    }
    /// VOLMESH-THIN (LEDGER SR1539): a WALL source, the size `h` on `surface` over the box [lo, hi] (general.rs: a
    /// protection violation between two faces that share no edge, its face's failing triangles' box): the same face source
    /// a per-face size is, so every triangle the next round makes in that part of the wall is under it, wherever its
    /// centroid lands.
    pub fn add_wall(&mut self, surface: Surface, lo: Vec3, hi: Vec3, h: f64) {
        self.src.push((Src::Face { surface, lo, hi }, h));
        self.min = self.min.min(h);
    }
    /// A restart source: the size `h` at `p`, dropped (false) when the field already asks h or less there.
    pub fn add_point(&mut self, p: Vec3, h: f64) -> bool {
        if self.at(p) <= h {
            return false;
        }
        let k = self.key(p);
        self.pts.entry(k).or_default().push((p, h));
        self.pts_min = self.pts_min.min(h);
        self.min = self.min.min(h);
        true
    }
}

/// CROSS-MESH (LEDGER SR1604), CONIC-MESH (SR1673): the radius of curvature of a cut's curved edge at `t`.
pub(crate) fn cross_radius(c: &Section, t: f64) -> f64 {
    let (_, d1, d2) = section_at(c, t);
    let s = d1.mag();
    s * s * s / d1.cross(d2).mag()
}

/// The box of an edge: its ends and, for a curved one, 32 samples padded by their sagitta.
fn edge_box(c: &Curve, t0: f64, t1: f64) -> (Vec3, Vec3) {
    let p0 = c.point(t0);
    let (mut lo, mut hi) = (p0, p0);
    let n = if matches!(c, Curve::Line { .. }) { 1 } else { 32 };
    for i in 1..=n {
        let p = c.point(t0 + (t1 - t0) * i as f64 / n as f64);
        lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    let pad = match c {
        Curve::Circle { r, .. } => r * (1.0 - libm::cos(PI / 32.0)),
        // CROSS-MESH (SR1604): a chord over dt leaves the curve by at most bend dt^2 / 8.
        Curve::CylCyl(c) => {
            let dt = (t1 - t0) / n as f64;
            c.bend() * dt * dt / 8.0
        }
        // CONIC-MESH (SR1673): the same bound.
        Curve::Ellipse { a, b, .. } => {
            let dt = (t1 - t0) / n as f64;
            a.max(*b) * dt * dt / 8.0
        }
        Curve::Conic(c) => {
            let dt = (t1 - t0) / n as f64;
            c.bend(t0, t1) * dt * dt / 8.0
        }
        // CONE-CYL (SR1665; SR1712): the same bound.
        Curve::ConeCyl(c) => {
            let dt = (t1 - t0) / n as f64;
            c.bend(t0, t1) * dt * dt / 8.0
        }
        _ => 0.0,
    };
    let v = Vec3::new(pad, pad, pad);
    (lo - v, hi + v)
}

fn face_box(b: &Brep, fi: usize) -> (Vec3, Vec3) {
    let mut out: Option<(Vec3, Vec3)> = None;
    if let (s @ Surface::Sphere { .. }, Some(uv)) = (b.faces[fi].surface, b.faces[fi].uv) {
        return sphere_box(&s, &uv);
    }
    for lp in b.face_loops(fi as u32) {
        for &ce in &b.loops[lp as usize].coedges {
            let e = &b.edges[b.coedges[ce as usize].edge as usize];
            let (lo, hi) = edge_box(&e.curve, e.t0, e.t1);
            out = Some(match out {
                None => (lo, hi),
                Some((a, c)) => (
                    Vec3::new(a.x.min(lo.x), a.y.min(lo.y), a.z.min(lo.z)),
                    Vec3::new(c.x.max(hi.x), c.y.max(hi.y), c.z.max(hi.z)),
                ),
            });
        }
    }
    out.unwrap_or((Vec3::ZERO, Vec3::ZERO))
}

/// VOLMESH-OCTREE-BOX (LEDGER SR1577): the high corner of a box that HOLDS the solid (general.rs's own box samples the
/// edges, and a full circle or a torus's bulge can pass it): each vertex, each circle edge as its whole circle, a cut's curved
/// edge by its padded samples (`edge_box`), each torus
/// as the whole torus, each sphere patch by `sphere_box`; a plane, cylinder or cone patch lies in the box of its edges.
/// Padded by `tol`.
pub(crate) fn solid_hi(b: &Brep, tol: Tol) -> Vec3 {
    let mut hi = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut take = |p: Vec3| hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    for v in &b.vertices {
        take(v.p);
    }
    let cube = |o: Vec3, r: f64| o + Vec3::new(r, r, r);
    for e in &b.edges {
        match e.curve {
            Curve::Circle { f, r } => {
                let w = |n: f64| r * libm::sqrt((1.0 - n * n).max(0.0));
                take(f.o + Vec3::new(w(f.z.x), w(f.z.y), w(f.z.z)));
            }
            // CROSS-MESH (SR1604): its sampled box, padded past every chord's sagitta.
            Curve::CylCyl(_) | Curve::Ellipse { .. } | Curve::Conic(_) | Curve::ConeCyl(_) => take(edge_box(&e.curve, e.t0, e.t1).1),
            _ => {}
        }
    }
    for face in &b.faces {
        match (face.surface, face.uv) {
            (Surface::Torus { f, major, minor, .. }, _) => take(cube(f.o, major + minor)),
            (s @ Surface::Sphere { .. }, Some(uv)) => take(sphere_box(&s, &uv).1),
            (Surface::Sphere { f, r }, None) => take(cube(f.o, r)),
            _ => {}
        }
    }
    cube(hi, tol.lin)
}

/// The body read (module doc step 1).
pub(crate) fn check_body(b: &Brep, tol: Tol) -> Result<(), Refusal> {
    match b.solids.len() {
        0 => return Err(Refusal::EmptyBody),
        1 => {}
        n => return Err(Refusal::MultipleSolids { solids: n as u32 }),
    }
    brep_core::validate(b, tol)?;
    for (i, f) in b.faces.iter().enumerate() {
        match (f.surface, f.uv) {
            (Surface::Plane { .. }, _) | (Surface::Cylinder { .. }, Some(_)) => {}
            // MESH-QUADRIC (SR1522): a patch clear of the axis (no pole, no apex) whose distance from it changes by
            // at most MAX_PATCH_RHO_RATIO; past either it stays refused by name.
            (s @ Surface::Cone { .. }, Some(uv)) if tip_of(&s, &uv, tol).is_some() => {}
            (s @ (Surface::Cone { .. } | Surface::Torus { .. }), Some(uv)) => {
                let (lo, hi) = rho_range(&s, &uv);
                let ring = !matches!(s, Surface::Torus { major, minor, .. } if major <= minor);
                if !(ring && lo > tol.lin && hi <= MAX_PATCH_RHO_RATIO * lo) {
                    return Err(Refusal::UnsupportedSurface { face: f.id, kind: s.kind() });
                }
            }
            // BALL-CUT (SR1718): a ball's face with a cut in it (SR1930) has edges that are no parallel and no meridian: refused, not read as one.
            (s @ Surface::Sphere { .. }, Some(uv)) if sphere_road(&s, &uv, tol).is_some() && !brep_core::trim::is_cut(b, i as u32) => {}
            (s, _) => return Err(Refusal::UnsupportedSurface { face: f.id, kind: s.kind() }),
        }
    }
    for e in &b.edges {
        // KEY-SEAT (SR1679): a crossing that is no whole turn (the seat of a half-round key, SR1935, SR1936) has no point outside its stretch, and the size,
        // the angle and the chain here ask over a turn.
        let part = matches!(&e.curve, Curve::CylCyl(c) if c.open().is_some()) || matches!(&e.curve, Curve::ConeCyl(c) if c.span.is_some());
        if part || !matches!(e.curve, Curve::Line { .. } | Curve::Circle { .. } | Curve::CylCyl(_) | Curve::Ellipse { .. } | Curve::Conic(_) | Curve::ConeCyl(_)) {
            return Err(Refusal::UnsupportedCurve { edge: e.id });
        }
    }
    Ok(())
}

/// Each edge's uses: (face, reversed).
fn edge_uses(b: &Brep) -> Vec<Vec<(u32, bool)>> {
    let mut uses: Vec<Vec<(u32, bool)>> = vec![Vec::new(); b.edges.len()];
    for (fi, _) in b.faces.iter().enumerate() {
        for lp in b.face_loops(fi as u32) {
            for &ce in &b.loops[lp as usize].coedges {
                let c = b.coedges[ce as usize];
                uses[c.edge as usize].push((fi as u32, c.reversed));
            }
        }
    }
    uses
}

/// The angle (degrees) between the two face half-planes of `e`, whose uses are `u`: at its middle, and on a cut's curved
/// edge (CROSS-MESH, SR1604; CONIC-MESH, SR1673), where it changes along the edge, the least of 65 places.
fn edge_degrees(b: &Brep, e: &brep_core::Edge, u: &[(u32, bool)]) -> Result<f64, Refusal> {
    let at = |tm: f64| -> Result<f64, Refusal> {
        let p = e.curve.point(tm);
        let t = e.curve.tangent(tm).unwrap_or(Vec3::ZERO);
        let w = |(fi, rev): (u32, bool)| -> Result<Vec3, Refusal> {
            let face = &b.faces[fi as usize];
            let s = if face.reversed { -1.0 } else { 1.0 };
            let n = match face.surface {
                Surface::Plane { f } => f.z * s,
                Surface::Cylinder { f, .. } => {
                    let d = p - f.o;
                    (d - f.z * d.dot(f.z)).normalize().map_err(|_| Refusal::Undecidable)? * s
                }
                // MESH-QUADRIC (SR1522): the surface's own normal at the point's (u, v).
                sf => {
                    let (u, v) = sf.uv_raw(p);
                    sf.normal(u, v).map_err(|_| Refusal::Undecidable)? * s
                }
            };
            let dir = if rev { -t } else { t };
            n.cross(dir).normalize().map_err(|_| Refusal::Undecidable)
        };
        let (w1, w2) = (w(u[0])?, w(u[1])?);
        Ok(libm::acos(w1.dot(w2).clamp(-1.0, 1.0)).to_degrees())
    };
    let mut degrees = at(0.5 * (e.t0 + e.t1))?;
    if Section::of(&e.curve).is_some() {
        for k in 0..=64 {
            degrees = degrees.min(at(e.t0 + (e.t1 - e.t0) * k as f64 / 64.0)?);
        }
    }
    Ok(degrees)
}

/// CROSS-SHARP (SR1713): the angle of each edge ([`edge_degrees`]), `None` where it has not two different faces. MESH-SLOPE (SR1849): where two glued
/// bodies share a face three meet at its edge, and the least angle of any two counts.
fn edge_angles(b: &Brep) -> Vec<Option<f64>> {
    let least = |e: &brep_core::Edge, u: &[(u32, bool)]| {
        let two = (0..u.len()).flat_map(|i| (i + 1..u.len()).map(move |j| (i, j))).filter(|&(i, j)| u[i].0 != u[j].0);
        two.filter_map(|(i, j)| edge_degrees(b, e, &[u[i], u[j]]).ok()).min_by(f64::total_cmp)
    };
    b.edges.iter().zip(&edge_uses(b)).map(|(e, u)| least(e, u)).collect()
}

/// The angle between each edge's two face half-planes (after the face corners: each refusal reachable on its own).
pub(crate) fn check_edges(b: &Brep, tol: Tol) -> Result<(), Refusal> {
    for (e, u) in b.edges.iter().zip(&edge_uses(b)) {
        if u.len() != 2 || u[0].0 == u[1].0 {
            continue;
        }
        let degrees = edge_degrees(b, e, u)?;
        if degrees < MIN_EDGE_DIHEDRAL_DEG - tol.ang.to_degrees() {
            return Err(Refusal::SharpEdge { edge: e.id, degrees });
        }
    }
    Ok(())
}

/// The 3D field (module doc step 2). With no curvature rule, a circle edge whose field size is past r x 45 degrees
/// refuses MeshTooCoarse (the swept road's rule).
pub(crate) fn resolve(b: &Brep, h: f64, field: &SizeField, tol: Tol) -> Result<Field3, Refusal> {
    let beta = field.grade - 1.0;
    let mut src: Vec<(Src, f64)> = Vec::new();
    for fs in &field.faces {
        // VUGSTUDYNAMES (SR1364): the durable word resolves to ONE face (THE resolver), never every face of a Name.
        let i = crate::face_slot(b, &fs.face)? as usize;
        let (lo, hi) = face_box(b, i);
        src.push((Src::Face { surface: b.faces[i].surface, lo, hi }, fs.h));
    }
    if let Some(n) = field.per_quarter_turn {
        for (i, f) in b.faces.iter().enumerate() {
            // MESH-QUADRIC (SR1522): a torus's tube curvature too (a cone's is its circle edges'; a sphere never gets here).
            let curv = match f.surface {
                Surface::Cylinder { r, .. } => Some(r),
                Surface::Sphere { r, .. } => Some(r),
                Surface::Torus { minor, .. } => Some(minor),
                _ => None,
            };
            if let Some(r) = curv {
                let hs = r * FRAC_PI_2 / n as f64;
                if !(hs > tol.lin) {
                    return Err(Refusal::SizeBelowTol { size: hs });
                }
                let (lo, hi) = face_box(b, i);
                src.push((Src::Face { surface: f.surface, lo, hi }, hs));
            }
        }
        for e in &b.edges {
            if let Curve::Circle { f, r } = e.curve {
                let hs = r * FRAC_PI_2 / n as f64;
                if !(hs > tol.lin) {
                    return Err(Refusal::SizeBelowTol { size: hs });
                }
                let (lo, hi) = edge_box(&e.curve, e.t0, e.t1);
                src.push((Src::Circle { f, r, lo, hi }, hs));
            }
            if let Some(c) = Section::of(&e.curve) {
                // CROSS-MESH (SR1604): the edge's own tightest turn, a little under the hole's radius. CONIC-MESH (SR1673): an
                // ellipse's or a conic's turn is far from even (a hyperbola's is tight at its tip and open along its arms), so it
                // is read piece by piece.
                let parts = if let Section::Cross(_) = c { 1 } else { CONIC_PARTS };
                for j in 0..parts {
                    let at = |k: usize| e.t0 + (e.t1 - e.t0) * k as f64 / (64 * parts) as f64;
                    let r = (0..=64).map(|k| cross_radius(&c, at(64 * j + k))).fold(f64::INFINITY, f64::min);
                    let hs = r * FRAC_PI_2 / n as f64;
                    if !(hs > tol.lin) {
                        return Err(Refusal::SizeBelowTol { size: hs });
                    }
                    if parts > 1 && hs >= h {
                        continue;
                    }
                    let (t0, t1) = (at(64 * j), at(64 * (j + 1)));
                    let (lo, hi) = edge_box(&e.curve, t0, t1);
                    src.push((Src::Cross { c, t0, t1, lo, hi }, hs));
                }
            }
        }
    }
    // DRILL-POINT (SR1675): a cone turns ever tighter toward its tip and no circle there says so: a point source on the tip.
    let mut tips: Vec<(Vec3, f64)> = Vec::new();
    let mirrored = mirror::asked(&edge_angles(b));
    for (fi, f, uv) in b.faces.iter().enumerate().filter_map(|(i, f)| f.uv.map(|uv| (i, f, uv))) {
        if let (Some(n), Some((tip, _, _))) = (field.per_quarter_turn, tip_of(&f.surface, &uv, tol)) {
            tips.push((f.surface.point(0.0, tip), TIP_SHARE * rho_range(&f.surface, &uv).1 * FRAC_PI_2 / n as f64));
            let rim = b.face_loops(fi as u32).any(|lp| b.loops[lp as usize].coedges.iter().any(|&ce| mirrored[b.coedges[ce as usize].edge as usize]));
            if rim {
                let far = if libm::fabs(uv.v0 - tip) > libm::fabs(uv.v1 - tip) { uv.v0 } else { uv.v1 };
                let v = tip + (far - tip) * RING_AT;
                let c = Curve::Circle { f: Frame { o: f.surface.frame().o + f.surface.frame().z * v, ..*f.surface.frame() }, r: rho_at(&f.surface, v) };
                if let Curve::Circle { f, r } = c {
                    let (lo, hi) = edge_box(&c, 0.0, TAU);
                    src.push((Src::Circle { f, r, lo, hi }, r * FRAC_PI_2 / n as f64));
                }
            }
        }
    }
    let min = src.iter().map(|s| s.1).fold(h, f64::min);
    let mut f3 = Field3 { h_far: h, beta, quarter: field.per_quarter_turn, src, pts: BTreeMap::new(), cell: h, pts_min: f64::INFINITY, min };
    for (p, h) in tips {
        f3.add_point(p, h);
    }
    if field.per_quarter_turn.is_none() {
        for e in &b.edges {
            let r = match &e.curve {
                Curve::Circle { r, .. } => Some(*r),
                Curve::CylCyl(c) => Some(c.r),
                _ => Section::of(&e.curve).map(|c| cross_radius(&c, 0.5 * (e.t0 + e.t1))),
            };
            if let Some(r) = r {
                let at = f3.at(e.curve.point(0.5 * (e.t0 + e.t1)));
                let max_h = r * MAX_ARC_STEP;
                if at > max_h + tol.lin {
                    return Err(Refusal::MeshTooCoarse { entity: Entity::Edge { id: e.id }, h: at, max_h });
                }
            }
        }
    }
    Ok(f3)
}

/// An edge's chain parameters (module doc step 3), ascending, the ends exactly t0 and t1.
pub(crate) fn chain(c: &Curve, t0: f64, t1: f64, f: &Field3, tol: Tol) -> Vec<f64> {
    // CROSS-MESH (SR1604): its speed changes along it, so the size is asked per unit of parameter.
    if let Some(x) = Section::of(c) {
        let speed = match &x {
            Section::Cross(x) => x.speed(),
            Section::Flat(o) => o.a.max(o.b),
            Section::Cone(x) => x.speed(t0, t1),
            Section::Taper(x) => x.speed(),
            Section::Ring(x) => x.speed(t0, t1),
            Section::Spoke(x) => x.speed(),
            Section::Lean(x) => x.speed(),
            Section::Ball(x) => x.r,
        };
        let cum = size::cumulative(speed * (t1 - t0), 1.0, f.min, t0, t1, &|t| {
            let (p, d, _) = section_at(&x, t);
            f.at(p) / d.mag()
        });
        let n = size::count(cum[cum.len() - 1], Some(t1 - t0), f.quarter, tol);
        return size::invert(&cum, n, t0, t1);
    }
    let (len, speed, arc) = match c {
        Curve::Circle { r, .. } => (r * (t1 - t0), *r, Some(t1 - t0)),
        _ => (t1 - t0, 1.0, None),
    };
    let cum = size::cumulative(len, speed, f.min, t0, t1, &|t| f.at(c.point(t)));
    let n = size::count(cum[cum.len() - 1], arc, f.quarter, tol);
    size::invert(&cum, n, t0, t1)
}

fn wrap_near(u: f64, lo: f64, hi: f64, tu: f64) -> Vec<f64> {
    let mut out = Vec::new();
    for k in -2..=2 {
        let c = u + TAU * k as f64;
        if c >= lo - tu && c <= hi + tu {
            out.push(c);
        }
    }
    out
}

/// Whether `c` is a parallel or a meridian of the ball whose frame is `f`.
fn straight_on_ball(c: &Curve, f: &Frame, tol: Tol) -> bool {
    let Curve::Circle { f: cf, .. } = c else { return false };
    let along = libm::fabs(cf.z.dot(f.z));
    along > 1.0 - tol.ang || along < tol.ang && (cf.o - f.o).mag() <= tol.lin
}

/// A face's 2D domain and loops (module doc step 4).
pub(crate) fn face_dom(b: &Brep, fi: usize, tol: Tol) -> Result<FaceDom, Refusal> {
    let face = &b.faces[fi];
    let s = if face.reversed { -1.0 } else { 1.0 };
    let mut loops: Loops = Vec::new();
    let mut maps: Vec<Vec<CoMap>> = Vec::new();
    let vpos = |v: u32| b.vertices[v as usize].p;
    match (face.surface, face.uv) {
        (Surface::Plane { f }, _) => {
            let fr = Frame { o: f.o, x: f.x, y: f.y * s, z: f.z * s };
            let dom = Dom::Plane { f: fr };
            for (li, lp) in b.face_loops(fi as u32).enumerate() {
                let mut row = Vec::new();
                let mut mrow = Vec::new();
                for (si, &ce) in b.loops[lp as usize].coedges.iter().enumerate() {
                    let c = b.coedges[ce as usize];
                    let e = &b.edges[c.edge as usize];
                    let (ta, tb) = b.coedge_range(ce);
                    let (va, vb) = b.coedge_ends(ce);
                    let (pa, pb) = (dom.to2(vpos(va)), dom.to2(vpos(vb)));
                    let mut warp = None;
                    let (curve, arc) = match e.curve {
                        Curve::Circle { f: cf, r } => {
                            let sg = if cf.z.dot(fr.z) > 0.0 { 1.0 } else { -1.0 };
                            let cc = dom.to2(cf.o);
                            let d = pa - cc;
                            let start = libm::atan2(d.y, d.x);
                            (C2::Arc { c: cc, r, start, sweep: (tb - ta) * sg }, Some((start, sg)))
                        }
                        Curve::Line { .. } => (C2::Line { from: pa, to: pb }, None),
                        // CONIC-MESH (SR1673): the ellipse or conic a cut leaves, in the flat that made it.
                        _ => {
                            let Some(c) = Section::of(&e.curve) else { return Err(Refusal::UnsupportedCurve { edge: e.id }) };
                            warp = Some(Warp::Flat { c, f: fr, ta, tb });
                            (C2::Line { from: pa, to: pb }, None)
                        }
                    };
                    row.push(Seg { curve, src: EntityId(c.edge), loop_: li as u32, index: si as u32, warp });
                    mrow.push(CoMap { edge: c.edge, v: (va, vb), ta, tb, arc });
                }
                loops.push(row);
                maps.push(mrow);
            }
            Ok(FaceDom { dom, loops, maps })
        }
        // VOLMESH-SPHERE (SR1566): a patch reaching a pole, in its stereographic picture: a parallel an arc about the
        // origin, a meridian a ray (its nodes even in the colatitude: `Seg::warp`), the pole the origin.
        (surf @ Surface::Sphere { f, r }, Some(uv)) if matches!(sphere_road(&surf, &uv, tol), Some(SphereRoad::Cap { .. })) => {
            let z = if uv.v0 + uv.v1 >= 0.0 { 1.0 } else { -1.0 };
            let dom = Dom::Stereo { f, r, z, turn: s * z };
            for (li, lp) in b.face_loops(fi as u32).enumerate() {
                let mut row = Vec::new();
                let mut mrow = Vec::new();
                for (si, &ce) in b.loops[lp as usize].coedges.iter().enumerate() {
                    let c = b.coedges[ce as usize];
                    let e = &b.edges[c.edge as usize];
                    let (ta, tb) = b.coedge_range(ce);
                    let (va, vb) = b.coedge_ends(ce);
                    let (pa, pb) = (dom.to2(vpos(va)), dom.to2(vpos(vb)));
                    let Curve::Circle { f: cf, .. } = e.curve else { return Err(Refusal::UnsupportedCurve { edge: e.id }) };
                    let along = cf.z.dot(f.z);
                    let (curve, arc, warp) = if libm::fabs(along) > 1.0 - tol.ang {
                        let sg = s * z * along.signum();
                        let start = libm::atan2(pa.y, pa.x);
                        (C2::Arc { c: Vec2::ZERO, r: pa.mag(), start, sweep: (tb - ta) * sg }, Some((start, sg)), None)
                    } else if libm::fabs(along) < tol.ang && (cf.o - f.o).mag() <= tol.lin {
                        let ray = if pa.mag() > pb.mag() { pa } else { pb };
                        let ray = ray / ray.mag();
                        let co = |p: Vec2| 2.0 * libm::atan(p.dot(ray) / (2.0 * r));
                        (C2::Line { from: pa, to: pb }, None, Some(Warp::Ray(co(pa), co(pb))))
                    } else {
                        return Err(Refusal::UnsupportedSurface { face: face.id, kind: surf.kind() });
                    };
                    row.push(Seg { curve, src: EntityId(c.edge), loop_: li as u32, index: si as u32, warp });
                    mrow.push(CoMap { edge: c.edge, v: (va, vb), ta, tb, arc });
                }
                loops.push(row);
                maps.push(mrow);
            }
            Ok(FaceDom { dom, loops, maps })
        }
        // DRILL-POINT (SR1675): a cone patch that reaches its tip, in the picture from the tip (`Dom::Tip`): a parallel an arc about the
        // origin, a ruling a ray, the tip the origin.
        (surf @ Surface::Cone { f, .. }, Some(uv)) if tip_of(&surf, &uv, tol).is_some() => {
            let (tip, l, e) = tip_of(&surf, &uv, tol).unwrap_or((0.0, 1.0, 1.0));
            let far = libm::fabs(uv.v0 - tip).max(libm::fabs(uv.v1 - tip)) * l;
            let dom = Dom::Tip { surface: surf, c: libm::pow(far, 1.0 - e) / e, e, turn: s, tip };
            for (li, lp) in b.face_loops(fi as u32).enumerate() {
                let mut row = Vec::new();
                let mut mrow = Vec::new();
                for (si, &ce) in b.loops[lp as usize].coedges.iter().enumerate() {
                    let c = b.coedges[ce as usize];
                    let ed = &b.edges[c.edge as usize];
                    let (ta, tb) = b.coedge_range(ce);
                    let (va, vb) = b.coedge_ends(ce);
                    let (pa, pb) = (dom.to2(vpos(va)), dom.to2(vpos(vb)));
                    let (curve, arc, warp) = match ed.curve {
                        Curve::Circle { f: cf, .. } => {
                            let sg = s * cf.z.dot(f.z).signum();
                            let start = libm::atan2(pa.y, pa.x);
                            (C2::Arc { c: Vec2::ZERO, r: pa.mag(), start, sweep: (tb - ta) * sg }, Some((start, sg)), None)
                        }
                        Curve::Line { .. } => {
                            let far = |v: u32| libm::fabs(surf.uv_raw(vpos(v)).1 - tip) * l;
                            (C2::Line { from: pa, to: pb }, None, Some(Warp::Ruling(far(va), far(vb), e)))
                        }
                        _ => return Err(Refusal::UnsupportedSurface { face: face.id, kind: surf.kind() }),
                    };
                    row.push(Seg { curve, src: EntityId(c.edge), loop_: li as u32, index: si as u32, warp });
                    mrow.push(CoMap { edge: c.edge, v: (va, vb), ta, tb, arc });
                }
                loops.push(row);
                maps.push(mrow);
            }
            Ok(FaceDom { dom, loops, maps })
        }
        // MESH-QUADRIC (SR1522): every surface of revolution as the cylinder always was (module doc step 4): each co-edge
        // a 2D line, u walked from the loop's first vertex by each parallel circle's advance; v each vertex's own,
        // a meridian circle's advance where it closes on itself, a torus's v wrapped into its box like u.
        (surf @ (Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Sphere { .. } | Surface::Torus { .. }), Some(uv)) => {
            let f = *surf.frame();
            let sigma = s;
            let rho = rho_ref(&surf, &uv);
            let dom = Dom::Rev { rho, sigma, surface: surf };
            let tu = tol.lin / rho;
            let wraps_v = matches!(surf, Surface::Torus { .. });
            let tv = match surf {
                Surface::Torus { minor, .. } => tol.lin / minor,
                _ => tol.lin,
            };
            let uraw = |p: Vec3| surf.uv_raw(p).0;
            let vcand = |p: Vec3| {
                let v = surf.uv_raw(p).1;
                if wraps_v { wrap_near(v, uv.v0, uv.v1, tv) } else { alloc::vec![v] }
            };
            for (li, lp) in b.face_loops(fi as u32).enumerate() {
                let ces = &b.loops[lp as usize].coedges;
                // Per co-edge: its u candidates at the start, its u advance, its v candidates at both ends, a meridian
                // circle's v advance.
                let mut info = Vec::new();
                for &ce in ces {
                    let c = b.coedges[ce as usize];
                    let e = &b.edges[c.edge as usize];
                    let (ta, tb) = b.coedge_range(ce);
                    let (va, vb) = b.coedge_ends(ce);
                    let (du, dv) = match e.curve {
                        // BALL-CUT (LEDGER SR1718): on a ball only a parallel and a meridian are straight in (u, v); any other circle, or a cut's own
                        // curve, is refused as the picture from the pole above refuses it.
                        ref c if matches!(surf, Surface::Sphere { .. }) && !straight_on_ball(c, &f, tol) => {
                            return Err(Refusal::UnsupportedSurface { face: face.id, kind: surf.kind() });
                        }
                        Curve::Circle { f: cf, .. } if libm::fabs(cf.z.dot(f.z)) < 0.5 => {
                            // A meridian: v advances with the edge's own angle, its sense read a step along it.
                            let v0 = surf.uv_raw(e.curve.point(ta)).1;
                            let mut d1 = surf.uv_raw(e.curve.point(ta + 1e-3 * (tb - ta))).1 - v0;
                            while d1 > PI {
                                d1 -= TAU;
                            }
                            while d1 < -PI {
                                d1 += TAU;
                            }
                            (0.0, Some(libm::fabs(tb - ta) * if d1 > 0.0 { 1.0 } else { -1.0 }))
                        }
                        Curve::Circle { f: cf, .. } => ((tb - ta) * if cf.z.dot(f.z) > 0.0 { 1.0 } else { -1.0 }, None),
                        Curve::Line { .. } => (0.0, None),
                        ref c => (Section::of(c).map_or(0.0, |x| x.on(&f).du(ta, tb)), None),
                    };
                    let cand = wrap_near(uraw(vpos(va)), uv.u0, uv.u1, tu);
                    info.push((c.edge, ta, tb, du, cand, vcand(vpos(va)), vcand(vpos(vb)), dv, (va, vb)));
                }
                let near = |cs: &[f64], x: f64| cs.iter().copied().min_by(|a, b| libm::fabs(a - x).total_cmp(&libm::fabs(b - x))).unwrap_or(x);
                let mut starts: Option<Vec<(f64, f64, f64)>> = None;
                'u0: for &u0 in &info[0].4 {
                    for &v0 in &info[0].5 {
                        let (mut cur, mut curv) = (u0, v0);
                        let mut st = Vec::new();
                        let mut ok = true;
                        for it in &info {
                            if !it.4.iter().any(|&c| libm::fabs(c - cur) <= tu) || wraps_v && !it.5.iter().any(|&c| libm::fabs(c - curv) <= tv) {
                                ok = false;
                                break;
                            }
                            let vs = if wraps_v { near(&it.5, curv) } else { it.5[0] };
                            let ve = match it.7 {
                                Some(d) => vs + d,
                                None => near(&it.6, vs),
                            };
                            st.push((cur, vs, ve));
                            cur += it.3;
                            curv = ve;
                        }
                        if ok && libm::fabs(cur - u0) <= tu && (!wraps_v || libm::fabs(curv - v0) <= tv) {
                            starts = Some(st);
                            break 'u0;
                        }
                    }
                }
                let starts = starts.ok_or(Refusal::BadParam("curved face loop does not close in its uv box"))?;
                let mut row = Vec::new();
                let mut mrow = Vec::new();
                for (si, it) in info.iter().enumerate() {
                    let (edge, ta, tb, du, ..) = *it;
                    let (u_s, v_s, v_e) = starts[si];
                    let a2 = Vec2::new(sigma * rho * u_s, s_of(&surf, rho, v_s));
                    let b2 = Vec2::new(sigma * rho * (u_s + du), s_of(&surf, rho, v_e));
                    // CROSS-MESH (SR1604), CONIC-MESH (SR1673): on a cylinder or a cone, the round faces a cut's edge bounds.
                    let warp = Section::of(&b.edges[edge as usize].curve).map(|c| Warp::Cross { c, on: surf, k: sigma * rho, x0: a2.x, ta, tb });
                    row.push(Seg { curve: C2::Line { from: a2, to: b2 }, src: EntityId(edge), loop_: li as u32, index: si as u32, warp });
                    mrow.push(CoMap { edge, v: it.8, ta, tb, arc: None });
                }
                loops.push(row);
                maps.push(mrow);
            }
            Ok(FaceDom { dom, loops, maps })
        }
        (s, _) => Err(Refusal::UnsupportedSurface { face: face.id, kind: s.kind() }),
    }
}

/// The smallest corner of a face (degrees) and the vertex there, from its 2D loops (material on the left).
pub(crate) fn sharpest_corner(fd: &FaceDom) -> Option<(f64, u32, u32)> {
    let mut best: Option<(f64, u32, u32)> = None;
    for (l, ms) in fd.loops.iter().zip(&fd.maps) {
        let n = l.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            // VOLMESH-SPHERE (SR1566): a seam run out to the pole and back turns there on material all round: no corner.
            if ms[i].edge == ms[(i + 1) % n].edge && matches!(fd.dom, Dom::Stereo { .. } | Dom::Tip { .. }) {
                continue;
            }
            let (a, b) = (&l[i], &l[(i + 1) % n]);
            let (tin, tout) = (a.tangent(a.range().1), b.tangent(b.range().0));
            let turn = libm::atan2(tin.cross(tout), tin.dot(tout));
            let deg = (PI - turn).to_degrees();
            if best.map_or(true, |x| deg < x.0) {
                best = Some((deg, b.loop_, b.index));
            }
        }
    }
    best
}

/// The face corner check (MIN_GENERAL_CORNER_DEG, SR1570), naming the face and the brep vertex.
pub(crate) fn check_corners(b: &Brep, doms: &[FaceDom]) -> Result<(), Refusal> {
    for (fi, fd) in doms.iter().enumerate() {
        if let Some((deg, li, si)) = sharpest_corner(fd) {
            if deg < MIN_GENERAL_CORNER_DEG {
                let lp = b.face_loops(fi as u32).nth(li as usize).unwrap_or(0);
                let ce = b.loops[lp as usize].coedges[si as usize];
                let (v, _) = b.coedge_ends(ce);
                return Err(Refusal::SharpFaceCorner { face: b.faces[fi].id, vertex: b.vertices[v as usize].id, degrees: deg });
            }
        }
    }
    Ok(())
}

/// ELLIPSE-MESH (LEDGER SR1712): whether two cylinders of `b` meet on an ellipse: two rounds at a corner (CHAIN-MITRE, SR1690), a mitred bend.
fn mitred(b: &Brep) -> bool {
    let round = |&(f, _): &(u32, bool)| matches!(b.faces[f as usize].surface, Surface::Cylinder { .. });
    b.edges.iter().zip(&edge_uses(b)).any(|(e, u)| matches!(e.curve, Curve::Ellipse { .. }) && u.len() == 2 && u.iter().all(round))
}

/// The surface mesh: every node (brep vertices first, then chain nodes, then face-interior nodes), every face triangle,
/// the chain segments with their curve parameters.
pub(crate) struct SurfMesh {
    pub pos: Vec<Vec3>,
    /// (face, three node ids), counter-clockwise in the face's 2D domain.
    pub tris: Vec<(u32, [u32; 3])>,
    /// (min, max) node ids -> (edge, the two parameters).
    pub segs: BTreeMap<(u32, u32), (u32, f64, f64)>,
    pub min_angle: f64,
    pub reconcile: u32,
    /// VOLMESH-LIP (SR1565): the boundary pieces a split was withheld from in the frozen pass (0: it settled).
    pub withheld: u32,
    /// ELLIPSE-MESH (SR1712): a body whose near ties general.rs takes though it has no cone, sphere or torus.
    pub ties: bool,
    /// EASE (SR1714): the mid nodes relax moved off their face, by their edge (del3 ids): filled by general.rs when a round is done.
    pub relaxed: BTreeMap<(u32, u32), Vec3>,
}

/// The dyadic snap of a 2D parameter cdt.rs produced by halving: its edge parameter (module doc step 4).
fn snap(m: &CoMap, ts: &[f64], t2: f64) -> f64 {
    let approx = m.te(t2);
    // The chain interval around it, in traversal order.
    let mut lo = 0;
    while lo + 1 < ts.len() && ts[lo + 1] <= approx {
        lo += 1;
    }
    let hi = (lo + 1).min(ts.len() - 1);
    let (mut a, mut b) = (ts[lo], ts[hi]);
    let (mut a2, mut b2) = (m.t2(a), m.t2(b));
    if a2 > b2 {
        core::mem::swap(&mut a, &mut b);
        core::mem::swap(&mut a2, &mut b2);
    }
    for _ in 0..64 {
        let mid2 = 0.5 * (a2 + b2);
        let mid = 0.5 * (a + b);
        if mid2 == t2 {
            return mid;
        }
        if t2 < mid2 {
            b = mid;
            b2 = mid2;
        } else {
            a = mid;
            a2 = mid2;
        }
    }
    approx
}

/// Mesh every face against shared chains until no face splits a chain, or `max_reconcile` reconciliations are made and
/// the chains freeze (module doc steps 3 and 4). `round` the restart round, for the refusal.
pub(crate) fn mesh_surface(b: &Brep, doms: &[FaceDom], f: &Field3, budget: u64, max_reconcile: u32, round: u32, tol: Tol) -> Result<SurfMesh, Refusal> {
    let mut chains: Vec<Vec<f64>> = b.edges.iter().map(|e| chain(&e.curve, e.t0, e.t1, f, tol)).collect();
    let mut out: Vec<Tri2> = Vec::new();
    // CROSS-SHARP (SR1713): the edges whose two faces start from one mirrored row of points; SHARP-40 (SR1715): those whose seams have a partner too.
    let (mirrored, seamed) = (mirror::asked(&edge_angles(b)), mirror::seamed(&edge_angles(b)));
    let mut reconcile = 0;
    let mut frozen = false;
    let mut withheld: u32;
    loop {
        out.clear();
        withheld = 0;
        let mut added: Vec<(u32, f64)> = Vec::new();
        let rows = mirror::rows(doms, &chains, &mirrored, &seamed);
        for (fi, fd) in doms.iter().enumerate() {
            let pieces = pieces(fd, &chains);
            let dom = fd.dom;
            let size = |q: Vec2| f.at(dom.lift(q)) * dom.scale(q);
            let (tri, held) = cdt::refine_held(&fd.loops, &pieces, &rows[fi], cdt::Size::Point(&size), budget, 1, frozen, tol)?;
            withheld += held;
            for be in &tri.boundary {
                let m = &fd.maps[be.loop_ as usize][be.segment as usize];
                let ts = &chains[m.edge as usize];
                for t2 in [be.t0, be.t1] {
                    if !ts.iter().any(|&t| m.t2(t) == t2) {
                        added.push((m.edge, snap(m, ts, t2)));
                    }
                }
            }
            out.push(tri);
        }
        if added.is_empty() {
            break;
        }
        reconcile += 1;
        // Frozen, only cdt.rs's phase A (a piece that is not an edge of its face's triangulation) still splits a chain.
        if frozen {
            let (e, t) = added[0];
            return Err(Refusal::NotConforming { rounds: round, at: b.edges[e as usize].curve.point(t), check: "frozen chain", times: 1 });
        }
        frozen = reconcile > max_reconcile;
        for (e, t) in added {
            let ts = &mut chains[e as usize];
            if !ts.contains(&t) {
                ts.push(t);
                ts.sort_by(|x, y| x.total_cmp(y));
            }
        }
    }
    // Node ids: brep vertices, then chain interior nodes edge by edge, then face interiors.
    let mut pos: Vec<Vec3> = b.vertices.iter().map(|v| v.p).collect();
    let mut cid: Vec<Vec<u32>> = Vec::with_capacity(chains.len());
    let mut segs = BTreeMap::new();
    for (ei, ts) in chains.iter().enumerate() {
        let e = &b.edges[ei];
        let mut ids = Vec::with_capacity(ts.len());
        for (k, &t) in ts.iter().enumerate() {
            let id = if k == 0 {
                e.v[0]
            } else if k + 1 == ts.len() {
                e.v[1]
            } else {
                pos.push(e.curve.point(t));
                (pos.len() - 1) as u32
            };
            ids.push(id);
        }
        for k in 0..ts.len() - 1 {
            let (a, c) = (ids[k], ids[k + 1]);
            segs.insert((a.min(c), a.max(c)), (ei as u32, ts[k], ts[k + 1]));
        }
        cid.push(ids);
    }
    let mut tris = Vec::new();
    let mut min_angle: f64 = 180.0;
    for (fi, (fd, tri)) in doms.iter().zip(&out).enumerate() {
        let mut map = vec![u32::MAX; tri.nodes.len()];
        for be in &tri.boundary {
            let m = &fd.maps[be.loop_ as usize][be.segment as usize];
            let ts = &chains[m.edge as usize];
            for (node, t2) in [(be.a, be.t0), (be.b, be.t1)] {
                let k = ts.iter().position(|&t| m.t2(t) == t2).ok_or(Refusal::Undecidable)?;
                map[node as usize] = cid[m.edge as usize][k];
            }
        }
        for (k, &q) in tri.nodes.iter().enumerate() {
            if map[k] == u32::MAX {
                pos.push(fd.dom.lift(q));
                map[k] = (pos.len() - 1) as u32;
            }
        }
        // MESH-QUADRIC (SR1522): a cone or torus face's triangles flipped to the Gabriel diagonal in 3D (`gabriel`).
        let flipped;
        let ts = match fd.dom {
            Dom::Rev { surface: Surface::Cone { .. } | Surface::Torus { .. }, .. } | Dom::Tip { .. } => {
                let p3: Vec<Vec3> = map.iter().map(|&g| pos[g as usize]).collect();
                // DRILL-POINT (SR1675): in a picture from the tip the seam is a slit inside the domain: an edge of the part, never flipped.
                let slit = matches!(fd.dom, Dom::Tip { .. });
                let held: BTreeSet<(u32, u32)> = tri.boundary.iter().filter(|_| slit).map(|b| (b.a.min(b.b), b.a.max(b.b))).collect();
                flipped = gabriel(&tri.tris, &tri.nodes, &p3, &held);
                &flipped
            }
            _ => &tri.tris,
        };
        for t in ts {
            tris.push((fi as u32, [map[t[0] as usize], map[t[1] as usize], map[t[2] as usize]]));
        }
        min_angle = min_angle.min(tri.min_angle_deg);
    }
    Ok(SurfMesh { pos, tris, segs, min_angle, reconcile, withheld, ties: mirrored.contains(&true) || mitred(b), relaxed: BTreeMap::new() })
}

/// MESH-QUADRIC (LEDGER SR1522): a face mesh's interior edges flipped until each triangle's equatorial ball (general.rs
/// `tri_ball`, the ball the protection step reads) is clear of the node across each of its interior edges, the Gabriel
/// condition under which a surface triangle is a face of the 3D Delaunay. A cone's or torus's uv-Delaunay triangles
/// are not always Gabriel in 3D: a near-rectangle there is not cocircular, and the CDT's diagonal may be the other one
/// (measured: the ring torus R 10 r 2 at 4 pieces per quarter turn restarted for tiling 16 .. 166 times a round). A flip
/// is taken only where the quad is convex in the face's 2D domain (both new triangles counter-clockwise) and the new pair
/// is itself clear; passes are bounded by the triangle count. A cylinder's face never comes here (its bits unchanged).
fn gabriel(tris: &[[u32; 3]], q: &[Vec2], p: &[Vec3], held: &BTreeSet<(u32, u32)>) -> Vec<[u32; 3]> {
    let mut t: Vec<[u32; 3]> = tris.to_vec();
    let inside = |a: u32, b: u32, c: u32, x: u32| {
        let ball = crate::general::tri_ball(p[a as usize], p[b as usize], p[c as usize]);
        (p[x as usize] - ball.c).mag_sq() < ball.r2 * (1.0 - 1e-9)
    };
    let ccw = |a: u32, b: u32, c: u32| (q[b as usize] - q[a as usize]).cross(q[c as usize] - q[a as usize]) > 0.0;
    for _ in 0..t.len().max(1) {
        // Each directed edge (a, b) -> (triangle, the vertex across).
        let mut at: BTreeMap<(u32, u32), (usize, u32)> = BTreeMap::new();
        for (k, tr) in t.iter().enumerate() {
            for i in 0..3 {
                at.insert((tr[i], tr[(i + 1) % 3]), (k, tr[(i + 2) % 3]));
            }
        }
        let mut done = vec![false; t.len()];
        let mut flips = 0;
        let keys: Vec<(u32, u32)> = at.keys().copied().filter(|&(a, b)| a < b && !held.contains(&(a, b))).collect();
        for (a, b) in keys {
            let (Some(&(k1, c)), Some(&(k2, d))) = (at.get(&(a, b)), at.get(&(b, a))) else { continue };
            if done[k1] || done[k2] || !(inside(a, b, c, d) || inside(b, a, d, c)) {
                continue;
            }
            // (a, b, c) and (b, a, d) become (a, d, c) and (d, b, c).
            if !(ccw(a, d, c) && ccw(d, b, c)) || inside(a, d, c, b) || inside(d, b, c, a) {
                continue;
            }
            t[k1] = [a, d, c];
            t[k2] = [d, b, c];
            done[k1] = true;
            done[k2] = true;
            flips += 1;
        }
        if flips == 0 {
            break;
        }
    }
    t
}

/// How near (mm, in the picture) two visits of one corner are one place: rounding, far under any size.
const PINCH: f64 = 1e-9;

/// The initial boundary pieces of a face from the chains: every chain node of every co-edge in traversal order. PINCH (LEDGER SR1677): a face's
/// outline may come to one corner twice (a pipe tee as wide in its branch as in its run, its seam through a point where the two rounds touch);
/// where it does, in one place of the picture, both visits have the one node.
pub(crate) fn pieces(fd: &FaceDom, chains: &[Vec<f64>]) -> Pieces {
    if matches!(fd.dom, Dom::Stereo { .. } | Dom::Tip { .. }) {
        return cap_pieces(fd, chains);
    }
    let mut nodes: Vec<Vec2> = Vec::new();
    let mut list = Vec::new();
    let mut corners: Vec<(u32, u32)> = Vec::new();
    for (li, l) in fd.loops.iter().enumerate() {
        // A node, and the parameters of the piece it starts.
        let mut row: Vec<(u32, u32, f64, f64)> = Vec::new();
        for (si, seg) in l.iter().enumerate() {
            let m = &fd.maps[li][si];
            let mut ts: Vec<f64> = chains[m.edge as usize].clone();
            if m.ta > m.tb {
                ts.reverse();
            }
            for w in ts.windows(2) {
                let (a2, b2) = (m.t2(w[0]), m.t2(w[1]));
                let p = seg.at(a2);
                let corner = (w[0] == ts[0]).then_some(m.v.0);
                let met = corners.iter().find(|&&(v, k)| Some(v) == corner && (nodes[k as usize] - p).mag() <= PINCH).map(|x| x.1);
                let k = met.unwrap_or(nodes.len() as u32);
                if met.is_none() {
                    nodes.push(p);
                    corners.extend(corner.map(|v| (v, k)));
                }
                row.push((k, si as u32, a2, b2));
            }
        }
        for (j, &(a, si, a2, b2)) in row.iter().enumerate() {
            list.push(Piece { a, b: row[(j + 1) % row.len()].0, li: li as u32, si, t0: a2, t1: b2, slit: false });
        }
    }
    Pieces { nodes, list }
}

/// VOLMESH-SPHERE (SR1566): `pieces` in a stereographic picture, where a full-turn cap's seam is one ray used twice: each
/// edge once (its second use a slit), one node per brep vertex.
fn cap_pieces(fd: &FaceDom, chains: &[Vec<f64>]) -> Pieces {
    let uses = |edge: u32| fd.maps.iter().flatten().filter(|m| m.edge == edge).count();
    let mut nodes: Vec<Vec2> = Vec::new();
    let mut list = Vec::new();
    let mut at: BTreeMap<u32, u32> = BTreeMap::new();
    let mut seen: Vec<u32> = Vec::new();
    for (li, l) in fd.loops.iter().enumerate() {
        for (si, seg) in l.iter().enumerate() {
            let m = &fd.maps[li][si];
            if seen.contains(&m.edge) {
                continue;
            }
            seen.push(m.edge);
            let mut ts: Vec<f64> = chains[m.edge as usize].clone();
            if m.ta > m.tb {
                ts.reverse();
            }
            let mut ids: Vec<u32> = Vec::with_capacity(ts.len());
            for (k, &t) in ts.iter().enumerate() {
                let end = if k == 0 { Some(m.v.0) } else if k + 1 == ts.len() { Some(m.v.1) } else { None };
                let mut fresh = || {
                    nodes.push(seg.at(m.t2(t)));
                    (nodes.len() - 1) as u32
                };
                ids.push(match end {
                    Some(v) => *at.entry(v).or_insert_with(fresh),
                    None => fresh(),
                });
            }
            for (w, t) in ids.windows(2).zip(ts.windows(2)) {
                list.push(Piece { a: w[0], b: w[1], li: li as u32, si: si as u32, t0: m.t2(t[0]), t1: m.t2(t[1]), slit: uses(m.edge) > 1 });
            }
        }
    }
    Pieces { nodes, list }
}
