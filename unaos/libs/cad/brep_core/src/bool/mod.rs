//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core booleans (VUG-BREP-2, LEDGER SR481): `union`, `difference`
//! and `intersection` of two solids whose meeting faces are planes and cylinders, every other case refused by name.
//!
//! The road, in order (each step's refusal is the answer; nothing is nudged):
//! 0. Both operands validate. Working vertices: the first operand's, then the second's; a vertex of the second
//!    within Tol.lin of one of the first IS that vertex (VUGCOINCIDENT, LEDGER SR1337).
//! 1. Face pairs whose boxes overlap go through THE closed-form table, `surface::intersect` (`NotClosedForm` by pair
//!    name propagates). A co-surface pair (SR1337) is recorded, not refused: two faces on one plane (either normal),
//!    or two cylinder uv-rectangles on one cylinder that touch along a circle or share their u-range (a whole band's seam is turned to the other's first: SEAM-TURN, SR1652, seam.rs); another
//!    co-surface cylinder pair refuses `Contact "partial overlap of coincident cylinder faces"`, a cone / sphere /
//!    torus pair `Contact "coincident cone, sphere or torus faces"`. A section on a cone / sphere / torus
//!    face refuses `Unsupported` (an ellipse that reaches neither face is skipped, near.rs), but a ring right across a cone
//!    face (CSINK-TIP, SR1625) or a flat across it (CUT-CONE, SR1627, conic.rs); a flat sloped across a cylinder is an
//!    ellipse (CUT-SLOPE, SR1626, section.rs).
//!    A pair about to be refused is skipped when one face is shown to stay clear of the other's surface (SR1601, near.rs).
//! 2. Contacts on edges (SR1337): a vertex of one operand on an edge of the other splits that edge at the vertex; an
//!    edge of each crossing at interior points of both is ONE new vertex splitting both (a tangent crossing refuses
//!    `Contact "tangent edges"`).
//! 3. Pierce: every edge against every face of the other operand it may meet; a crossing inside the face is a NEW
//!    vertex; an edge lying in the face is an imprint (step 4); a crossing on the face's boundary not split at step 2
//!    refuses `Contact "edge meets edge"`; a tangent touch inside the face refuses `"edge tangent to face"`.
//! 4. Sections: on each intersection curve every working vertex lying in both faces, sorted; each interval whose
//!    midpoint lies inside both faces is a section edge; one on the boundary of one face and inside the other is a
//!    piece of an existing edge, an IMPRINT on the second face (SR1337); on both boundaries, two coincident pieces.
//!    Each co-surface pair imprints every boundary piece of one face whose midpoint lies inside the other.
//! 5. Every source edge splits at its split points; a piece of the second operand with the same end vertices and
//!    midpoint as one of the first IS that piece. Every face splits by its sections and imprints: a planar face by a
//!    2D dart arrangement, a cylinder face (a uv-rectangle: mass.rs and tess.rs read no other curved face) only by
//!    full-span iso lines into its uv grid, each side of a cell the chain of pieces along it; a cylinder face cut part
//!    way, or already cut (CUT-CURVED, LEDGER SR1559, src/trim.rs), by the same dart arrangement in its unrolled plane
//!    (split.rs `split_cut`); an untouched face is copied.
//! 6. Each sub-face's interior sample is classified against the other operand (classify.rs) and [`select`] keeps or
//!    drops it (the table lives there and nowhere else). 6b: an imprint every kept use of which is by pieces of ONE
//!    source face is erased and that face re-split, so a face is split only where a kept part meets a dropped one.
//! 6c. REGULARISE (VUGMERGEEDGE, LEDGER SR1348), on the same working structures, to a fixed point (passes of (B) then
//!    (A), each sub and each edge merged at most once per pass, until a pass changes nothing; bounded by the used
//!    edges, past which it refuses `BadRef "boolean regularise did not settle"`). Nothing is re-intersected or
//!    re-classified: a merged face keeps one part's surface, a merged edge one part's curve.
//!    (B) two kept faces sharing edges, on one surface (`surface::intersect` Coincident; planes with their outward
//!    normals agreeing; co-cylinder uv boxes with the same u-range and abutting v-ranges), no shared edge an operand's
//!    own edge between two of its faces one in each, each shared edge used by just these two faces once each: the
//!    shared edges go and the faces become one;
//!    a plane's loops re-linked vertex to vertex (one outer by `area2`, the rest holes), a cylinder's built by THE cell
//!    loop builder (`cell_loop`, split_cylinder's).
//!    (A) a working vertex two edges meet at, both used twice by the same faces, on one line or one circle (by
//!    `curve_dist`, Tol.lin): the vertex goes and the edges become one on the first's curve (two arcs meeting again
//!    close into one closed edge of span TAU on the surviving vertex: a cylinder's seam vertex, which also carries the
//!    seam, so it has three edges and stays).
//!    LEFT AS TWO, the one list of what 6c does not merge (each pinned by a test in tests/merge.rs `left_as_two_*`):
//!      | case                                                           | stays             | owed                       |
//!      | co-cylinder faces, seams on different generators, neither free | two side faces    | VUG-BREP-MERGE-SEAMS       |
//!      |   to turn (each has a rounded rim; else seam.rs turns one)      |                   |                            |
//!      | co-cylinder pieces adjacent across a LINE (u-adjacent); today   | two faces         | VUG-BREP-MERGE-UCYL        |
//!      |   refused upstream, `Contact "partial overlap of coincident    |                   |                            |
//!      |   cylinder faces"`, so no result carries the pair yet          |                   |                            |
//!      | a merge whose loop would touch itself at a vertex (a hole       | two faces         | VUG-BREP-MERGE-PINCH       |
//!      |   touching the outer loop, a pinched face)                      |                   |                            |
//!      | two adjacent faces of ONE operand on one surface, across that   | two faces         | VUG-BREP-MERGE-SKETCH      |
//!      |   operand's own edge (a sketch line the person split; extrude  |                   |                            |
//!      |   and revolve do not regularise either), even after one of     |                   |                            |
//!      |   them merged with a face of the other operand                 |                   |                            |
//!      | a vertex reference's ring naming a merged part (rings compare   | refuses NoSuch    | VUG-BREP-MERGE-VERTEX-LIFT |
//!      |   exactly; faces and edges lift)                                |                   |                            |
//!      | a cut cylinder face (SR1559) and another part of its surface   | two faces         | VUG-BREP-MERGE-TRIM        |
//!      | an edge more than two faces use (a contact, not a seam)        | refused as before | none (CoEdgeCount)         |
//! 7. Sew: every result edge used once each way, else `NotClosed`, or `CoEdgeCount` when more than twice (two solids
//!    joined along an edge only); shells are the connected components, a shell of positive volume starts a solid, a
//!    void joins the solid that contains it; a vertex two shells share, or one inside a result face or edge it does
//!    not bound, refuses `Contact "solids meet at a vertex"`; `validate` judges the result.
//!
//! Names: a kept sub-face keeps its source face's `Name` (the persistent reference across a boolean, resolved by
//! [`faces_named`]); a kept piece of a source edge keeps its edge's; a section edge is `Boolean / Section` with the
//! two source face Ids, a pierce vertex `Boolean / Section` with (edge Id, face Id), an edge / edge crossing vertex
//! (edge Id, edge Id). Result Ids are minted fresh in a fixed order, so the same inputs give the same Ids; Ids across
//! two operands collide, and so do two operands' Names.
//! VUGNAMES (LEDGER SR1331): a kept face's `src` is `Source::Operand { k, of }` (k = 0 for the first argument), so
//! the persistent reference (src/names.rs) of every result face, and of every edge and vertex by its faces, tells the
//! operands apart; a face SPLIT into pieces keeps one source on each piece, and its reference refuses `Ambiguous`.
//! A same-side overlap is kept from the first operand only, as one face with step 6b (SR1337).
//! VUGMERGEEDGE (LEDGER SR1348): a face 6c merged keeps its primary part's `src` (the lowest (operand, face): operand
//! 0's when it contributed) and lists every other part's `Operand` source, and each part's own `also`, in
//! `Face::also`; an unmerged face carries its source face's `also` in its operand. A merged edge keeps its first piece's
//! Name.
//! A union of disjoint solids is two solids of one shell each; an empty result (zero volume) is an empty Brep.

use crate::Refusal;
use crate::build::Seg2;
use crate::classify::{
    Body, Class, FaceGeo, Located, Where, all_faces, area2, axis_cylinder, class_of, face_geo, from2, in_face, inner_point,
    outward, plane_frame, seg2, start_angle, start_bend, to2, where2,
};
use crate::curve::{Curve, Frame};
use crate::section::Oval;
use geom_core::{
    Circle2, CircleCircle, CirclePlane, Line, Line2, LineCircle, LineCylinder, LinePlane, LineRevolution, Plane, Tol, Vec2, Vec3,
    circle_circle2, circle_plane, line_circle2, line_cylinder, line_plane, line_revolution,
};
use crate::mass::shell_volume;
use crate::names::Source;
use crate::surface::{Intersection, Surface, SurfaceKind, intersect};
use crate::topo::{Brep, Face, Id, Name, OpKind, Role, UvBox};
use crate::validate::validate;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::f64::consts::{PI, TAU};

mod near;
mod regularise;
mod seam; // SEAM-TURN (SR1652)
mod split;
pub use near::{CONE_NEAR, CROSS_NEAR, RING_NEAR, SLOPE_NEAR, TAPER_NEAR};
use near::{clear_of, face_clear, misses};
use regularise::regularise;
use split::face_subs;

/// The boolean operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Union,
    Difference,
    Intersection,
}

/// A ∪ B.
pub fn union(a: &Brep, b: &Brep, tol: Tol) -> Result<Brep, Refusal> {
    boolean(a, b, Op::Union, tol)
}

/// A − B.
pub fn difference(a: &Brep, b: &Brep, tol: Tol) -> Result<Brep, Refusal> {
    boolean(a, b, Op::Difference, tol)
}

/// A ∩ B.
pub fn intersection(a: &Brep, b: &Brep, tol: Tol) -> Result<Brep, Refusal> {
    boolean(a, b, Op::Intersection, tol)
}

/// The faces (slots) carrying `name`: several when a boolean split the face.
pub fn faces_named(b: &Brep, name: Name) -> Vec<u32> {
    (0..b.faces.len() as u32).filter(|&i| b.faces[i as usize].name == name).collect()
}

/// THE selection table of the booleans (VUGCOINCIDENT, LEDGER SR1337): whether a fragment of operand `operand`
/// (0 = A, the first argument; 1 = B) classified `class` against the other solid is kept by `op`. `Some(flip)` keeps
/// it (`flip`: its orientation reversed, B's part of A − B), `None` drops it.
///
/// ```text
///   fragment of        union        intersection    difference A - B
///   A, In              drop         keep            drop
///   A, Out             keep         drop            keep
///   A, OnSame          keep         keep            drop
///   A, OnOpposite      drop         drop            keep
///   B, In              drop         keep            keep, flipped
///   B, Out             keep         drop            drop
///   B, OnSame          drop         drop            drop
///   B, OnOpposite      drop         drop            drop
/// ```
///
/// On = the fragment lies on a face of the other solid (within Tol, snapped, never a coin flip); Same / Opposite =
/// that face's outward normal points the fragment's way or the other way. The regularised set operations (Requicha &
/// Voelcker, "Boolean operations in solid modeling: boundary evaluation and merging algorithms", Proc. IEEE 73(1),
/// 1985; Mäntylä, An Introduction to Solid Modeling, 1988, ch. 15): union keeps ONE copy of a same-side overlap (A's)
/// and drops an opposite one (the solids touch across it); A − B keeps A's part of an opposite overlap and drops a
/// same-side one; intersection keeps a same-side overlap (A's) and drops an opposite one.
pub fn select(op: Op, operand: usize, class: Class) -> Option<bool> {
    match (op, operand, class) {
        (Op::Union, 0, Class::Out | Class::OnSame) | (Op::Union, 1, Class::Out) => Some(false),
        (Op::Intersection, 0, Class::In | Class::OnSame) | (Op::Intersection, 1, Class::In) => Some(false),
        (Op::Difference, 0, Class::Out | Class::OnOpposite) => Some(false),
        (Op::Difference, 1, Class::In) => Some(true),
        _ => None,
    }
}

type Bx = (Vec3, Vec3);

struct WVert {
    p: Vec3,
    name: Name,
    /// The operand vertices this working vertex is (both when snapped), for a refusal's names.
    ids: [Option<Id>; 2],
}

struct WEdge {
    curve: Curve,
    t0: f64,
    t1: f64,
    v: [u32; 2],
    name: Name,
}

/// A point where an edge of operand `k` is split: a vertex of the other operand on it, an edge / edge crossing, or a
/// pierce of a face of the other operand.
struct Split {
    k: usize,
    edge: u32,
    t: f64,
    v: u32,
}

struct Sub {
    k: usize,
    src: u32,
    surface: Surface,
    reversed: bool,
    uv: Option<UvBox>,
    loops: Vec<Vec<(u32, bool)>>,
    sample: Vec3,
    normal: Vec3,
    /// VUGMERGEEDGE (SR1348): the other (operand, source face) parts step 6c merged into this sub, sorted; empty for
    /// every sub before 6c. (k, src) is the primary part: the lowest of all.
    parts: Vec<(usize, u32)>,
    /// CUT-CURVED (SR1559): a cut cylinder sub (its loops are not its uv box): step 6c never merges it.
    trim: bool,
}

fn low(id: Id) -> Result<u32, Refusal> {
    u32::try_from(id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a section name"))
}

fn section_name(a: Id, b: Id) -> Result<Name, Refusal> {
    Ok(Name { op: OpKind::Boolean, role: Role::Section, a: low(a)?, b: low(b)? })
}

/// The Contact refusal with `a` the first operand's entity.
fn contact(what: &'static str, k: usize, mine: Id, other: Id) -> Refusal {
    if k == 0 { Refusal::Contact { what, a: mine, b: other } } else { Refusal::Contact { what, a: other, b: mine } }
}

fn grow(bx: &mut Bx, p: Vec3) {
    bx.0 = Vec3::new(bx.0.x.min(p.x), bx.0.y.min(p.y), bx.0.z.min(p.z));
    bx.1 = Vec3::new(bx.1.x.max(p.x), bx.1.y.max(p.y), bx.1.z.max(p.z));
}

fn pad(bx: Bx, d: f64) -> Bx {
    let v = Vec3::new(d, d, d);
    (bx.0 - v, bx.1 + v)
}

fn overlap(a: &Bx, b: &Bx) -> bool {
    a.0.x <= b.1.x && b.0.x <= a.1.x && a.0.y <= b.1.y && b.0.y <= a.1.y && a.0.z <= b.1.z && b.0.z <= a.1.z
}

fn contains(a: &Bx, p: Vec3) -> bool {
    overlap(a, &(p, p))
}

/// A conservative box of an edge: 32 samples on a curve plus their sagitta, and Tol.
fn edge_box(br: &Brep, ei: usize, tol: Tol) -> Bx {
    let e = &br.edges[ei];
    let p0 = e.curve.point(e.t0);
    let mut bx = (p0, p0);
    let n = match e.curve {
        Curve::Line { .. } => 1,
        _ => 32,
    };
    for i in 1..=n {
        grow(&mut bx, e.curve.point(e.t0 + (e.t1 - e.t0) * i as f64 / n as f64));
    }
    let sag = e.curve.max_radius(e.t0, e.t1).map_or(0.0, |r| r * (1.0 - libm::cos(PI / 32.0)));
    pad(bx, tol.lin + sag)
}

/// A conservative box of a face: its edges' boxes, and for a curved face a 16 x 16 uv grid plus its sagitta.
fn face_box(br: &Brep, fi: u32, tol: Tol) -> Bx {
    let f = &br.faces[fi as usize];
    let mut bx: Option<Bx> = None;
    for lp in br.face_loops(fi) {
        for &ce in &br.loops[lp as usize].coedges {
            let eb = edge_box(br, br.coedges[ce as usize].edge as usize, tol);
            match bx.as_mut() {
                Some(x) => {
                    grow(x, eb.0);
                    grow(x, eb.1);
                }
                None => bx = Some(eb),
            }
        }
    }
    let mut bx = bx.unwrap_or((Vec3::ZERO, Vec3::ZERO));
    if let Some(uv) = f.uv {
        let s = &f.surface;
        let n = 16;
        for i in 0..=n {
            for j in 0..=n {
                let u = uv.u0 + (uv.u1 - uv.u0) * i as f64 / n as f64;
                let v = uv.v0 + (uv.v1 - uv.v0) * j as f64 / n as f64;
                grow(&mut bx, s.point(u, v));
            }
        }
        let k = 1.0 - libm::cos(PI / 16.0);
        let r = match *s {
            Surface::Plane { .. } => 0.0,
            Surface::Cylinder { r, .. } | Surface::Sphere { r, .. } => r,
            Surface::Cone { r0, k: kk, .. } => libm::fabs(r0) + libm::fabs(kk) * libm::fabs(uv.v0).max(libm::fabs(uv.v1)),
            Surface::Torus { major, minor, .. } => major + minor,
        };
        bx = pad(bx, r * k);
    }
    pad(bx, tol.lin)
}

/// A section on a curved face the road does not split.
const ON_CONE: &str = "section on a cone, sphere or torus face";

/// CSINK-TIP (SR1625): whether circle `c` is a ring about the axis of cone face `f`, a cone clear of its apex: the one section
/// of a cone face the road splits (split.rs `split_cone`), across the whole of the face's turn. A circle that leaves the other
/// face crosses an edge of it, which step 3 finds.
fn whole_ring(f: &Face, c: &Curve, tol: Tol) -> bool {
    let (Surface::Cone { f: g, r0, k }, Some(uv), Curve::Circle { f: cf, .. }) = (f.surface, f.uv, c) else { return false };
    let (x, y, _) = g.local(cf.o);
    (r0 + k * uv.v0).min(r0 + k * uv.v1) > tol.lin
        && cf.z.cross(g.z).mag() <= tol.ang
        && libm::hypot(x, y) <= tol.lin
}

/// How a curve meets a surface.
enum Meet {
    /// The curve lies on the surface.
    On,
    /// Curve parameters, each with `true` when the touch is tangent.
    At(Vec<(f64, bool)>),
    /// CUT-CROSS (SR1562): no closed form: the caller asks near.rs whether the edge stays clear of the face.
    Open,
}

/// Edge curve x surface in closed form: line / plane, line / cylinder, circle / plane, and circle / cylinder through
/// `surface::intersect` (the circle read as the cylinder of its own axis).
fn curve_surface(c: &Curve, s: &Surface, tol: Tol) -> Result<Meet, Refusal> {
    let told = |m: Option<Option<Vec<(f64, bool)>>>| Ok(m.map_or(Meet::Open, |m| m.map_or(Meet::On, Meet::At)));
    match (c, s) {
        // CUT-TORUS (SR1721): torcut.rs answers for a rounding, and for an edge on one.
        (Curve::Torus(k), _) => told(crate::torcut::meets(k, s, tol)?),
        (_, Surface::Torus { .. }) => told(crate::torcut::pierces(c, s, tol)?),
        // VUGBREPSWAP (SR492): geom_core's `line_plane` (the edge's `dir` is unit, so its `t` is the curve parameter).
        (Curve::Line { o, dir }, Surface::Plane { f }) => {
            Ok(match line_plane(&Line::new(*o, *dir)?, &Plane::from_point_normal(f.o, f.z)?, tol) {
                LinePlane::Point { t, .. } => Meet::At(vec![(t, false)]),
                LinePlane::Parallel => Meet::At(Vec::new()),
                LinePlane::InPlane => Meet::On,
            })
        }
        // VUGQUADRIC (SR1325): line / cylinder and circle / plane are geom_core's closed forms (moved there).
        (Curve::Line { o, dir }, Surface::Cylinder { f, r }) => {
            Ok(match line_cylinder(&Line { point: *o, dir: *dir }, &axis_cylinder(f, *r), tol) {
                LineCylinder::Miss => Meet::At(Vec::new()),
                LineCylinder::On => Meet::On,
                LineCylinder::Tangent(t) => Meet::At(vec![(t, true)]),
                LineCylinder::Two(t0, t1) => Meet::At(vec![(t0, false), (t1, false)]),
            })
        }
        (Curve::Circle { f: cf, r }, Surface::Plane { f }) => {
            Ok(match circle_plane(cf.o, cf.x, cf.y, *r, &Plane { normal: f.z, d: f.z.dot(f.o) }, tol) {
                CirclePlane::On => Meet::On,
                CirclePlane::Miss => Meet::At(Vec::new()),
                CirclePlane::Tangent(t) => Meet::At(vec![(t, true)]),
                CirclePlane::Two(t0, t1) => Meet::At(vec![(t0, false), (t1, false)]),
            })
        }
        (Curve::Circle { f: cf, r }, Surface::Cylinder { .. }) => {
            if let Some(at) = near::upright(cf, *r, s, tol)? {
                return Ok(Meet::At(at));
            }
            if matches!(s, Surface::Cylinder { f, .. } if cf.z.cross(f.z).mag() > tol.ang) {
                return Ok(Meet::Open);
            }
            let own = Surface::Cylinder { f: *cf, r: *r };
            // VUGBREPSWAP (SR492): each generator's foot on the circle's plane is geom_core's `line_plane`.
            let cp = Plane::from_point_normal(cf.o, cf.z)?;
            Ok(match intersect(&own, s, tol)? {
                Intersection::Coincident => Meet::On,
                Intersection::Curves(ls) => {
                    let tangent = ls.len() == 1;
                    let mut v = Vec::new();
                    for l in ls {
                        if let Curve::Line { o, dir } = l {
                            if let LinePlane::Point { p, .. } = line_plane(&Line::new(o, dir)?, &cp, tol) {
                                let (x, y, _) = cf.local(p);
                                v.push((libm::atan2(y, x), tangent));
                            }
                        }
                    }
                    Meet::At(v)
                }
                _ => Meet::At(Vec::new()),
            })
        }
        // CUT-CONE (SR1627): a line against a cone is geom_core's (its double cone: a hit on the other nappe is outside every
        // face); a circle square to the cone's axis is two circles; a flat's section holds or meets another flat in closed form.
        (Curve::Line { o, dir }, Surface::Cone { .. }) => {
            let rev = s.revolution().ok_or(Refusal::Unsupported("a cone of zero slope"))?;
            Ok(match line_revolution(&Line::new(*o, *dir)?, &rev, tol) {
                LineRevolution::On => Meet::On,
                LineRevolution::Hits(h) => Meet::At(h),
            })
        }
        (Curve::Circle { f: cf, r }, Surface::Cone { f, r0, k }) if cf.z.cross(f.z).mag() <= tol.ang => {
            let (x, y, v) = f.local(cf.o);
            let there = r0 + k * v;
            if there <= tol.lin {
                return Ok(Meet::Open);
            }
            let own = Circle2::new(Vec2::new(0.0, 0.0), *r)?;
            let c = f.o + f.z * v;
            let (cx, cy, _) = cf.local(c);
            let ang = |q: Vec2| libm::atan2(q.y, q.x);
            Ok(match circle_circle2(&own, &Circle2::new(Vec2::new(cx, cy), there)?, tol) {
                CircleCircle::Coincident => Meet::On,
                CircleCircle::Two(p, q) => Meet::At(vec![(ang(p), false), (ang(q), false)]),
                CircleCircle::Tangent(p) => Meet::At(vec![(ang(p), true)]),
                _ if libm::hypot(x, y) <= tol.lin && libm::fabs(there - r) <= tol.lin => Meet::On,
                _ => Meet::At(Vec::new()),
            })
        }
        (Curve::Conic(c), Surface::Plane { f }) => Ok(c.meets(f, tol).map_or(Meet::On, Meet::At)),
        // Where its radius is the cylinder's (a bore reamed out through a keyed chamfer).
        (Curve::Conic(k), Surface::Cylinder { f, r }) if k.f.z.cross(f.z).mag() <= tol.ang && libm::hypot(f.local(k.f.o).0, f.local(k.f.o).1) <= tol.lin => {
            let least = k.nearest();
            Ok(if libm::fabs(least - r) <= tol.lin {
                Meet::At(vec![(k.tips()[0], true)])
            } else {
                match k.within(*r) {
                    Some((lo, hi)) if hi - lo < TAU => Meet::At(vec![(lo, false), (hi, false)]),
                    _ => Meet::At(Vec::new()),
                }
            })
        }
        (Curve::Conic(k), Surface::Cone { .. }) => {
            let (lo, hi) = k.domain();
            let (m, w) = ((lo + hi) * 0.5, (hi - lo) * 0.25);
            let on = (0..9).all(|i| s.distance(k.point(m + w * (i as f64 - 4.0) / 4.0)) <= tol.lin);
            Ok(if on { Meet::On } else { Meet::Open })
        }
        // COLLAR-OVER-CUT (SR1726): an edge that lies on the cylinder, and a flat square to the wall across it.
        (Curve::CylCyl(_), Surface::Cylinder { .. }) if (0..9).all(|i| s.distance(c.point(TAU * i as f64 / 9.0)) <= tol.lin) => Ok(Meet::On),
        (Curve::CylCyl(x), Surface::Plane { f }) => Ok(near::mouth_at(x, f, tol)?.map_or(Meet::Open, Meet::At)),
        (Curve::CylCyl(_) | Curve::Conic(_) | Curve::ConeCyl(_), _) | (_, Surface::Cone { .. }) => Ok(Meet::Open),
        // CUT-SLOPE (SR1626): a flat meets an ellipse as it does a circle (its half-axes for the radius); a cylinder either holds the
        // whole of it (two of their sections meet in at most eight points) or the edge must be shown to stay clear.
        (Curve::Ellipse { f: cf, a, b }, Surface::Plane { f }) => {
            Ok(match circle_plane(cf.o, cf.x * *a, cf.y * *b, 1.0, &Plane { normal: f.z, d: f.z.dot(f.o) }, tol) {
                CirclePlane::On => Meet::On,
                CirclePlane::Miss => Meet::At(Vec::new()),
                CirclePlane::Tangent(t) => Meet::At(vec![(t, true)]),
                CirclePlane::Two(t0, t1) => Meet::At(vec![(t0, false), (t1, false)]),
            })
        }
        (Curve::Ellipse { .. }, _) => {
            let on = (0..9).all(|i| s.distance(c.point(TAU * i as f64 / 9.0)) <= tol.lin);
            Ok(if on { Meet::On } else { Meet::Open })
        }
        _ => Err(Refusal::Unsupported("an ellipse or NURBS edge, or an edge against a cone, sphere or torus face")),
    }
}

fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

/// The parameters strictly inside edge `ei` (of operand `k`) where it crosses face `fo` of the other operand.
/// `split` holds the points already splitting the edge (step 2): a crossing there is owned by step 2. An edge lying
/// on the face's surface gives none (SR1337: its pieces inside the face are imprints, step 4).
#[allow(clippy::too_many_arguments)]
fn edge_meets(
    src: &Brep,
    ei: usize,
    k: usize,
    oth: &Brep,
    fo: usize,
    g: &FaceGeo,
    fbox: &Bx,
    split: &[Vec3],
    tol: Tol,
) -> Result<Vec<f64>, Refusal> {
    let e = &src.edges[ei];
    let face = &oth.faces[fo];
    let mut out = Vec::new();
    let meet = curve_surface(&e.curve, &face.surface, tol)?;
    if let Meet::Open = meet {
        let why = match (&face.surface, &e.curve) {
            (_, Curve::Torus(_)) | (Surface::Torus { .. }, _) => near::RING_NEAR, // CUT-TORUS (SR1721)
            (_, Curve::ConeCyl(_)) => TAPER_NEAR,
            (Surface::Cone { .. }, _) => ON_CONE,
            (_, Curve::Ellipse { .. }) => SLOPE_NEAR,
            (_, Curve::Conic(_)) => CONE_NEAR,
            _ => CROSS_NEAR,
        };
        return if clear_of(&e.curve, e.t0, e.t1, &face.surface, fbox, tol) { Ok(out) } else { Err(Refusal::Unsupported(why)) };
    }
    if let Meet::At(ts) = meet {
        let (p0, p1) = (src.vertices[e.v[0] as usize].p, src.vertices[e.v[1] as usize].p);
        for (t, tangent) in ts {
            let t = match e.curve {
                Curve::Line { .. } => t,
                _ => e.t0 + wrap(t - e.t0),
            };
            if !(t > e.t0 && t < e.t1) {
                continue;
            }
            let p = e.curve.point(t);
            if p.dist(p0) <= tol.lin || p.dist(p1) <= tol.lin {
                continue; // a vertex: its contacts are the vertex snap, the vertex-on-edge split or a section end
            }
            if split.iter().any(|q| q.dist(p) <= tol.lin) {
                continue; // split at step 2 (a vertex of the other operand, or an edge / edge crossing)
            }
            match in_face(g, p, tol)? {
                Where::Outside => {}
                Where::Boundary => return Err(contact("edge meets edge", k, e.id, face.id)),
                Where::Inside => {
                    if tangent {
                        return Err(contact("edge tangent to face", k, e.id, face.id));
                    }
                    out.push(t);
                }
            }
        }
    }
    Ok(out)
}

fn curve_dist(c: &Curve, p: Vec3) -> f64 {
    match c {
        Curve::Line { o, dir } => {
            let d = p - *o;
            (d - *dir * d.dot(*dir)).mag()
        }
        Curve::Circle { f, r } => {
            let (x, y, z) = f.local(p);
            libm::hypot(libm::hypot(x, y) - *r, z)
        }
        Curve::CylCyl(c) => c.dist(p),
        Curve::Conic(c) => c.dist(p),
        Curve::ConeCyl(c) => c.dist(p),
        Curve::Torus(c) => c.dist(p),
        Curve::Ellipse { f, a, b } => Oval { f: *f, a: *a, b: *b }.dist(p),
        Curve::Nurbs(_) => f64::INFINITY,
    }
}

fn curve_param(c: &Curve, p: Vec3) -> f64 {
    match c {
        Curve::Line { o, dir } => (p - *o).dot(*dir),
        Curve::Circle { f, .. } => {
            let (x, y, _) = f.local(p);
            wrap(libm::atan2(y, x))
        }
        Curve::CylCyl(c) => c.param(p),
        Curve::Conic(c) => c.param(p),
        Curve::ConeCyl(c) => c.param(p),
        Curve::Torus(c) => c.param(p),
        Curve::Ellipse { f, a, b } => Oval { f: *f, a: *a, b: *b }.param(p),
        Curve::Nurbs(_) => 0.0,
    }
}

/// The parameter of a point on an edge's curve, in the edge's own range (a circle's angle unwrapped from t0).
fn edge_param(c: &Curve, t0: f64, p: Vec3) -> f64 {
    match c {
        Curve::Circle { .. } | Curve::CylCyl(_) | Curve::Ellipse { .. } | Curve::Conic(_) | Curve::ConeCyl(_) | Curve::Torus(_) => t0 + wrap(curve_param(c, p) - t0),
        _ => curve_param(c, p),
    }
}

fn param_tol(c: &Curve, tol: Tol) -> f64 {
    match c {
        Curve::Circle { r, .. } => tol.lin / *r,
        Curve::CylCyl(c) => tol.lin / c.r,
        Curve::ConeCyl(c) => tol.lin / c.r,
        Curve::Ellipse { a, b, .. } => tol.lin / a.min(*b),
        _ => tol.lin,
    }
}

fn by_first(x: &(f64, u32), y: &(f64, u32)) -> Ordering {
    x.0.partial_cmp(&y.0).unwrap_or(Ordering::Equal)
}

/// A point on a circle frame's circle within Tol.
fn on_circle(f: &Frame, r: f64, p: Vec3, tol: Tol) -> bool {
    let (x, y, z) = f.local(p);
    libm::fabs(z) <= tol.lin && libm::fabs(libm::hypot(x, y) - r) <= tol.lin
}

/// A line (o, dir) against a circle: the meeting points, each with `true` when the touch is tangent.
fn line_circle3(o: Vec3, dir: Vec3, cf: &Frame, r: f64, tol: Tol) -> Result<Vec<(Vec3, bool)>, Refusal> {
    let pl = Plane::from_point_normal(cf.o, cf.z)?;
    Ok(match line_plane(&Line::new(o, dir)?, &pl, tol) {
        LinePlane::Point { p, .. } => {
            if on_circle(cf, r, p, tol) {
                vec![(p, false)]
            } else {
                Vec::new()
            }
        }
        LinePlane::Parallel => Vec::new(),
        LinePlane::InPlane => {
            let (x, y, _) = cf.local(o);
            let l2 = Line2::new(Vec2::new(x, y), Vec2::new(dir.dot(cf.x), dir.dot(cf.y)))?;
            let at = |q: Vec2| cf.at(q.x, q.y, 0.0);
            match line_circle2(&l2, &Circle2::new(Vec2::new(0.0, 0.0), r)?, tol) {
                LineCircle::Miss => Vec::new(),
                LineCircle::Tangent(q) => vec![(at(q), true)],
                LineCircle::Two(p, q) => vec![(at(p), false), (at(q), false)],
            }
        }
    })
}

/// Two circles: the meeting points, each with `true` when the touch is tangent (coincident circles: none).
fn circle_circle3(f1: &Frame, r1: f64, f2: &Frame, r2: f64, tol: Tol) -> Result<Vec<(Vec3, bool)>, Refusal> {
    if f1.z.cross(f2.z).mag() <= tol.ang && libm::fabs((f2.o - f1.o).dot(f1.z)) <= tol.lin {
        let (x, y, _) = f1.local(f2.o);
        let at = |q: Vec2| f1.at(q.x, q.y, 0.0);
        let (k1, k2) = (Circle2::new(Vec2::new(0.0, 0.0), r1)?, Circle2::new(Vec2::new(x, y), r2)?);
        return Ok(match circle_circle2(&k1, &k2, tol) {
            CircleCircle::Two(p, q) => vec![(at(p), false), (at(q), false)],
            CircleCircle::Tangent(p) => vec![(at(p), true)],
            _ => Vec::new(),
        });
    }
    let c1 = Curve::Circle { f: *f1, r: r1 };
    let pl = Plane { normal: f2.z, d: f2.z.dot(f2.o) };
    let ts = match circle_plane(f1.o, f1.x, f1.y, r1, &pl, tol) {
        CirclePlane::Two(a, b) => vec![(a, false), (b, false)],
        CirclePlane::Tangent(a) => vec![(a, true)],
        _ => Vec::new(),
    };
    Ok(ts.into_iter().map(|(t, tg)| (c1.point(t), tg)).filter(|(p, _)| on_circle(f2, r2, *p, tol)).collect())
}

/// Where two edge curves cross (lines and circles, a circle and a cut wall's edge; any other curve kind: none. CUT-CROSS SR1562: a cross section's edge that
/// meets an edge of the other body comes within Tol of a face that edge borders, and step 3 refuses it there).
fn edge_cross(c1: &Curve, c2: &Curve, tol: Tol) -> Result<Vec<(Vec3, bool)>, Refusal> {
    match (c1, c2) {
        (Curve::Line { o: o1, dir: d1 }, Curve::Line { o: o2, dir: d2 }) => {
            if d1.cross(*d2).mag() <= tol.ang {
                return Ok(Vec::new());
            }
            // The closest points of the two lines (unit directions).
            let w = *o1 - *o2;
            let (b, d, e) = (d1.dot(*d2), d1.dot(w), d2.dot(w));
            let den = 1.0 - b * b;
            let (s, t) = ((b * e - d) / den, (e - b * d) / den);
            let (p1, p2) = (*o1 + *d1 * s, *o2 + *d2 * t);
            Ok(if p1.dist(p2) <= tol.lin { vec![(p1, false)] } else { Vec::new() })
        }
        (Curve::Line { o, dir }, Curve::Circle { f, r }) | (Curve::Circle { f, r }, Curve::Line { o, dir }) => {
            line_circle3(*o, *dir, f, *r, tol)
        }
        (Curve::Circle { f: f1, r: r1 }, Curve::Circle { f: f2, r: r2 }) => circle_circle3(f1, *r1, f2, *r2, tol),
        // COLLAR-OVER-CUT (SR1726): a collar's seam, and its rim, across the edge of the cut in the wall it lies on.
        (l @ Curve::Line { .. }, e @ (Curve::Ellipse { .. } | Curve::CylCyl(_))) | (e @ (Curve::Ellipse { .. } | Curve::CylCyl(_)), l @ Curve::Line { .. }) => near::along_wall(l, e, tol),
        (Curve::Circle { f, r }, e @ (Curve::Ellipse { .. } | Curve::CylCyl(_))) | (e @ (Curve::Ellipse { .. } | Curve::CylCyl(_)), Curve::Circle { f, r }) => {
            let Meet::At(ts) = curve_surface(e, &Surface::Plane { f: *f }, tol)? else { return Ok(Vec::new()) };
            Ok(ts.into_iter().map(|(t, touch)| (e.point(t), touch)).filter(|p| on_circle(f, *r, p.0, tol)).collect())
        }
        _ => Ok(Vec::new()),
    }
}

/// A co-surface face pair the road settles (SR1337), or the refusal by name: two faces on one plane; two cylinder
/// uv-rectangles on one cylinder whose axial overlap is at most Tol.lin (they touch along a circle) or whose u-ranges
/// are the same set in a common frame (full / full with the seams on one generator, or equal partial ranges). COLLAR-OVER-CUT (SR1726): or
/// one whole band and one cut wall (`cut`, per face), each printed on the other as two flats are.
fn cosurface(fa: &Face, fb: &Face, cut: [bool; 2], tol: Tol) -> Result<(), Refusal> {
    let refuse = |what| Err(contact(what, 0, fa.id, fb.id));
    match (fa.surface, fb.surface) {
        (Surface::Plane { .. }, Surface::Plane { .. }) => Ok(()),
        (Surface::Cylinder { f: f1, r }, Surface::Cylinder { f: f2, .. }) => {
            let (Some(u1), Some(u2)) = (fa.uv, fb.uv) else { return Err(Refusal::Unsupported("trimmed curved face")) };
            let z = |v: f64| (f2.o + f2.z * v - f1.o).dot(f1.z);
            let (zb0, zb1) = (z(u2.v0), z(u2.v1));
            let lo = u1.v0.max(zb0.min(zb1));
            let hi = u1.v1.min(zb0.max(zb1));
            if hi - lo <= tol.lin {
                return Ok(());
            }
            if cut[0] != cut[1] && seam::whole(if cut[0] { &u2 } else { &u1 }, tol) {
                return Ok(());
            }
            if cut[0] || cut[1] {
                return refuse(COSURFACE_CUT);
            }
            let ang = |p: Vec3| {
                let (x, y, _) = f1.local(p);
                libm::atan2(y, x)
            };
            let (pb0, pb1) = (fb.surface.point(u2.u0, u2.v0), fb.surface.point(u2.u1, u2.v0));
            let start = if f2.z.dot(f1.z) > 0.0 { ang(pb0) } else { ang(pb1) };
            let tu = tol.lin / r;
            let d = wrap(start - u1.u0);
            let same_start = d <= tu || d >= TAU - tu;
            if same_start && libm::fabs((u1.u1 - u1.u0) - (u2.u1 - u2.u0)) <= tu {
                Ok(())
            } else {
                refuse("partial overlap of coincident cylinder faces")
            }
        }
        _ if cut[0] || cut[1] => refuse(COSURFACE_CUT),
        _ => refuse("coincident cone, sphere or torus faces"),
    }
}

/// CORNER-RIB (LEDGER SR1666): whether round face `fi` of operand `k` ends at `m` on an edge past which its own body goes on in a flat
/// lying on the other operand's flat `fo` (a fillet's tangent line, a gusset drawn down onto the plate). There the two bodies share that
/// flat and the line is the round's edge printed on `fo`, nothing touches in passing. Any other tangent stays refused: a rod lying on a
/// plate, a hole that grazes a side, though a seam should stand on the line.
#[allow(clippy::too_many_arguments)]
fn flows_on(s: &Brep, k: usize, fi: usize, fo: usize, efaces: &[Vec<u32>], cosurf: &[(usize, usize)], m: Vec3, tol: Tol) -> bool {
    s.edges.iter().zip(efaces).any(|(e, fs)| {
        fs.contains(&(fi as u32))
            && curve_dist(&e.curve, m) <= tol.lin
            && fs.iter().any(|&g| s.faces[g as usize].surface.kind() == SurfaceKind::Plane && cosurf.contains(&if k == 0 { (g as usize, fo) } else { (fo, g as usize) }))
    })
}

/// The boundary pieces (working edges) of a face, from its edges' piece rows.
fn bound_of(fedges: &[u32], pieces: &[Vec<(u32, bool)>]) -> Vec<u32> {
    fedges.iter().flat_map(|&e| pieces[e as usize].iter().map(|p| p.0)).collect()
}

/// VUG-HOLE-FEATURE (SR1560): whether circle `c` is a whole edge of face `fi` of `s` (its rim), so a section along it lies
/// on the face's boundary all round. No edge of the plane it was cut from can pierce the face there but across that rim,
/// which the edge / edge step finds, so the pair is not marked for the pierce step.
fn is_rim(s: &Brep, fi: usize, fedges: &[Vec<u32>], c: &Curve, tol: Tol) -> bool {
    let Curve::Circle { f, r } = c else { return false };
    fedges[fi].iter().any(|&e| {
        let e = &s.edges[e as usize];
        matches!(&e.curve, Curve::Circle { f: g, r: q } if g.o.dist(f.o) <= tol.lin && g.z.cross(f.z).mag() <= tol.ang && libm::fabs(q - r) <= tol.lin)
            && libm::fabs(e.t1 - e.t0) >= TAU - tol.ang
    })
}

fn mid(w: &WEdge) -> Vec3 {
    w.curve.point((w.t0 + w.t1) * 0.5)
}


fn boolean(a: &Brep, b: &Brep, op: Op, tol: Tol) -> Result<Brep, Refusal> {
    combine(a, b, op, tol).map(|r| r.0)
}

/// What step 6c did to one boolean's result (VUGMERGEEDGE, LEDGER SR1348): the passes it ran (the last one changes
/// nothing), the face merges (B) and the edge merges (A).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Regularised {
    pub passes: u32,
    pub faces: u32,
    pub edges: u32,
}

/// The boolean `op` of `a` and `b` with what its regularisation (step 6c) did; [`union`], [`difference`] and
/// [`intersection`] are this without the count.
pub fn combine(a: &Brep, b: &Brep, op: Op, tol: Tol) -> Result<(Brep, Regularised), Refusal> {
    validate(a, tol)?;
    validate(b, tol)?;
    // CUT-BAND-FLANGE (SR1655): a cut wall ringed where a whole band of the other body ends on it.
    let ring_a = seam::ringed(a, b, tol);
    let ring_b = seam::ringed(b, a, tol);
    let rings = [ring_a.as_ref().map_or(&[][..], |x| &x.1), ring_b.as_ref().map_or(&[][..], |x| &x.1)];
    let (a, b) = (ring_a.as_ref().map_or(a, |x| &x.0), ring_b.as_ref().map_or(b, |x| &x.0));
    // SEAM-TURN (SR1652): two overlapping bands of one cylinder start on one generator, where either's seam is free to move.
    let turned_b = seam::turned(b, a, tol);
    let b = turned_b.as_ref().unwrap_or(b);
    let turned_a = seam::turned(a, b, tol);
    let a = turned_a.as_ref().unwrap_or(a);
    // TOUCHING-BANDS (SR1669): where a was the one to turn, to a band of b that cannot, b's other bands follow it, whichever body is first.
    let again = turned_a.as_ref().and_then(|a| seam::turned(b, a, tol));
    let b = again.as_ref().unwrap_or(b);
    let ops = [a, b];
    let (na, nb) = (a.faces.len(), b.faces.len());

    // Per face: classification geometry and box; the edges each face uses and the faces each edge borders.
    let mut geo: [Vec<FaceGeo>; 2] = [Vec::new(), Vec::new()];
    let mut fbox: [Vec<Bx>; 2] = [Vec::new(), Vec::new()];
    let mut ebox: [Vec<Bx>; 2] = [Vec::new(), Vec::new()];
    let mut fedges: [Vec<Vec<u32>>; 2] = [Vec::new(), Vec::new()];
    let mut efaces: [Vec<Vec<u32>>; 2] = [Vec::new(), Vec::new()];
    for k in 0..2 {
        let s = ops[k];
        efaces[k] = vec![Vec::new(); s.edges.len()];
        ebox[k] = (0..s.edges.len()).map(|ei| edge_box(s, ei, tol)).collect();
        for fi in 0..s.faces.len() as u32 {
            geo[k].push(face_geo(s, fi)?);
            fbox[k].push(face_box(s, fi, tol));
            let mut es: Vec<u32> = Vec::new();
            for lp in s.face_loops(fi) {
                for &ce in &s.loops[lp as usize].coedges {
                    let e = s.coedges[ce as usize].edge;
                    if !es.contains(&e) {
                        es.push(e);
                        efaces[k][e as usize].push(fi);
                    }
                }
            }
            fedges[k].push(es);
        }
    }

    // 0. Working vertices; a vertex of B within Tol.lin of a vertex of A is that vertex.
    let mut wv: Vec<WVert> = a.vertices.iter().map(|v| WVert { p: v.p, name: v.name, ids: [Some(v.id), None] }).collect();
    let mut vw: [Vec<u32>; 2] = [(0..a.vertices.len() as u32).collect(), Vec::new()];
    for v in &b.vertices {
        match (0..a.vertices.len()).find(|&i| wv[i].p.dist(v.p) <= tol.lin) {
            Some(i) => {
                wv[i].ids[1] = Some(v.id);
                vw[1].push(i as u32);
            }
            None => {
                vw[1].push(wv.len() as u32);
                wv.push(WVert { p: v.p, name: v.name, ids: [None, Some(v.id)] });
            }
        }
    }

    // 1. Face pairs through the closed-form table; co-surface pairs recorded.
    let mut sects: Vec<(usize, usize, Curve)> = Vec::new();
    let mut cosurf: Vec<(usize, usize)> = Vec::new();
    let mut met = vec![vec![false; nb]; na];
    for fa in 0..na {
        for fb in 0..nb {
            if !overlap(&fbox[0][fa], &fbox[1][fb]) {
                continue;
            }
            let (sa, sb) = (&a.faces[fa].surface, &b.faces[fb].surface);
            let (ida, idb) = (a.faces[fa].id, b.faces[fb].id);
            // KEYWAY-END-CORNERS (SR1601): asked only where the pair is about to be refused.
            let apart = || {
                face_clear(&a.faces[fa], sb, &fbox[1][fb], tol) || face_clear(&b.faces[fb], sa, &fbox[0][fa], tol)
            };
            let meet = match intersect(sa, sb, tol) {
                Err(_) if apart() => continue,
                x => x?,
            };
            match meet {
                Intersection::Empty => {}
                Intersection::Coincident => {
                    cosurface(&a.faces[fa], &b.faces[fb], [crate::trim::is_cut(a, fa as u32), crate::trim::is_cut(b, fb as u32)], tol)?;
                    cosurf.push((fa, fb));
                }
                Intersection::Point(p) => {
                    if in_face(&geo[0][fa], p, tol)? != Where::Outside && in_face(&geo[1][fb], p, tol)? != Where::Outside {
                        return Err(contact("faces touch at a point", 0, ida, idb));
                    }
                }
                Intersection::Curves(cs) => {
                    let ok = |s: &Surface| matches!(s, Surface::Plane { .. } | Surface::Cylinder { .. });
                    for c in cs {
                        if let Curve::Ellipse { .. } | Curve::Conic(_) | Curve::ConeCyl(_) | Curve::Torus(_) = c {
                            // CUT-CROSS (SR1562): the far plane of a tilted hole's cutter meets the shaft's endless
                            // cylinder, not the shaft: such a section crosses nothing.
                            if misses(&c, &fbox[0][fa], &fbox[1][fb], tol) {
                                continue;
                            }
                        }
                        // CUT-TORUS (SR1721): any section of a rounding by a flat or a cylinder (but its own rim, below).
                        if near::ring_pair(sa, sb) {
                            let rim = if ok(sa) { is_rim(b, fb, &fedges[1], &c, tol) } else { is_rim(a, fa, &fedges[0], &c, tol) };
                            if !rim {
                                if apart() {
                                    continue;
                                }
                                if let Curve::Torus(k) = &c {
                                    for (t, said) in k.crossings() {
                                        if in_face(&geo[0][fa], k.point(t), tol)? != Where::Outside && in_face(&geo[1][fb], k.point(t), tol)? != Where::Outside {
                                            return Err(said);
                                        }
                                    }
                                }
                                sects.push((fa, fb, c));
                                met[fa][fb] = true;
                                continue;
                            }
                        }
                        // CUT-CONE (SR1627): a flat's section of a cone face, or its two rulings when it holds the tip.
                        let flat = matches!((sa, sb), (Surface::Plane { .. }, Surface::Cone { .. }) | (Surface::Cone { .. }, Surface::Plane { .. }));
                        if let Curve::Conic(k) = &c {
                            let cone = if ok(sa) { &b.faces[fb] } else { &a.faces[fa] };
                            if k.steep(crate::trim::Round::of(&cone.surface).zip(cone.uv).map_or(0.0, |(r, uv)| r.wide(&uv))) > crate::conic::MAX_STEEP {
                                return Err(Refusal::Unsupported(crate::conic::NEAR_TIP));
                            }
                        }
                        // CONE-CYL (SR1665): a round face's section of a cone, or two cones' in the flat they share.
                        let round = matches!(c, Curve::ConeCyl(_)) || matches!((sa, sb, &c), (Surface::Cone { .. }, Surface::Cone { .. }, Curve::Conic(_)));
                        if round && apart() {
                            continue;
                        }
                        if (flat || round) && !matches!(c, Curve::Circle { .. }) {
                            // A section like any other.
                        } else if !ok(sa) || !ok(sb) {
                            // VUG-HOLE-FEATURE (SR1560): the curved face's own rim circle (a countersink's mouth flush with
                            // its plane) crosses nothing: it is an imprint on the plane, as a cylinder's rim is.
                            if (ok(sa) || is_rim(a, fa, &fedges[0], &c, tol)) && (ok(sb) || is_rim(b, fb, &fedges[1], &c, tol)) {
                                sects.push((fa, fb, c));
                                continue;
                            }
                            if apart() {
                                break;
                            }
                            // CSINK-TIP (SR1625): a whole ring of a cone face (a countersink deeper than its plate).
                            let ring = |f: &Face, o: &Surface| ok(o) && whole_ring(f, &c, tol);
                            if !flat && !ring(&a.faces[fa], sb) && !ring(&b.faces[fb], sa) {
                                return Err(Refusal::Unsupported(ON_CONE));
                            }
                        }
                        sects.push((fa, fb, c));
                        met[fa][fb] = true;
                    }
                }
            }
        }
    }

    // 2. Contacts on edges: a vertex of one operand on an edge of the other; an edge / edge crossing.
    let mut splits: Vec<Split> = Vec::new();
    let interior = |k: usize, ei: usize, p: Vec3| -> Option<f64> {
        let e = &ops[k].edges[ei];
        if curve_dist(&e.curve, p) > tol.lin {
            return None;
        }
        let t = edge_param(&e.curve, e.t0, p);
        let (p0, p1) = (ops[k].vertices[e.v[0] as usize].p, ops[k].vertices[e.v[1] as usize].p);
        if t > e.t0 && t < e.t1 && p.dist(p0) > tol.lin && p.dist(p1) > tol.lin { Some(t) } else { None }
    };
    for k in 0..2 {
        let o = 1 - k;
        for (vi, v) in ops[o].vertices.iter().enumerate() {
            let w = vw[o][vi];
            for ei in 0..ops[k].edges.len() {
                let e = &ops[k].edges[ei];
                if !contains(&ebox[k][ei], v.p) || vw[k][e.v[0] as usize] == w || vw[k][e.v[1] as usize] == w {
                    continue;
                }
                if let Some(t) = interior(k, ei, v.p) {
                    splits.push(Split { k, edge: ei as u32, t, v: w });
                }
            }
        }
    }
    for ea in 0..a.edges.len() {
        for eb in 0..b.edges.len() {
            if !overlap(&ebox[0][ea], &ebox[1][eb]) {
                continue;
            }
            for (p, tangent) in edge_cross(&a.edges[ea].curve, &b.edges[eb].curve, tol)? {
                let (Some(ta), Some(tb)) = (interior(0, ea, p), interior(1, eb, p)) else { continue };
                let (ida, idb) = (a.edges[ea].id, b.edges[eb].id);
                if tangent {
                    return Err(contact("tangent edges", 0, ida, idb));
                }
                let v = wv.len() as u32;
                wv.push(WVert { p, name: section_name(ida, idb)?, ids: [None, None] });
                splits.push(Split { k: 0, edge: ea as u32, t: ta, v });
                splits.push(Split { k: 1, edge: eb as u32, t: tb, v });
            }
        }
    }

    // 3. Pierce: edges against the faces of the other operand that their own faces met.
    let mut pierce: Vec<Split> = Vec::new();
    for k in 0..2 {
        let (src, oth, o) = (ops[k], ops[1 - k], 1 - k);
        for ei in 0..src.edges.len() {
            let at: Vec<Vec3> = splits.iter().filter(|s| s.k == k && s.edge == ei as u32).map(|s| wv[s.v as usize].p).collect();
            for fo in 0..oth.faces.len() {
                let meets = efaces[k][ei].iter().any(|&fs| if k == 0 { met[fs as usize][fo] } else { met[fo][fs as usize] });
                if !meets || !overlap(&ebox[k][ei], &fbox[o][fo]) {
                    continue;
                }
                for t in edge_meets(src, ei, k, oth, fo, &geo[o][fo], &fbox[o][fo], &at, tol)? {
                    let p = src.edges[ei].curve.point(t);
                    pierce.push(Split { k, edge: ei as u32, t, v: wv.len() as u32 });
                    wv.push(WVert { p, name: section_name(src.edges[ei].id, oth.faces[fo].id)?, ids: [None, None] });
                }
            }
        }
    }
    splits.extend(pierce);

    // 4. Sections: spans between the working vertices on each curve that lie in both faces.
    let mut we: Vec<WEdge> = Vec::new();
    let mut sections: Vec<(u32, u32, u32)> = Vec::new();
    // Imprints awaiting their piece: (face operand, face, the bounding face's operand and face, end vertices, midpoint).
    let mut pend: Vec<(usize, usize, usize, usize, u32, u32, Vec3)> = Vec::new();
    for (fa, fb, c) in &sects {
        let (fa, fb) = (*fa, *fb);
        let mut pts: Vec<(f64, u32)> = Vec::new();
        for (wi, w) in wv.iter().enumerate() {
            if !contains(&fbox[0][fa], w.p) || !contains(&fbox[1][fb], w.p) || curve_dist(c, w.p) > tol.lin {
                continue;
            }
            if in_face(&geo[0][fa], w.p, tol)? != Where::Outside && in_face(&geo[1][fb], w.p, tol)? != Where::Outside {
                pts.push((curve_param(c, w.p), wi as u32));
            }
        }
        pts.sort_by(by_first);
        let mut spans: Vec<(f64, f64, u32, u32)> = Vec::new();
        let round = match c {
            Curve::Conic(k) => k.closed(), // a parabola or hyperbola is a line to this step: it runs in and out
            _ => matches!(c, Curve::Circle { .. } | Curve::CylCyl(_) | Curve::Ellipse { .. } | Curve::ConeCyl(_) | Curve::Torus(_)),
        };
        if round {
            if pts.is_empty() {
                spans.push((0.0, TAU, u32::MAX, u32::MAX));
            }
            for i in 0..pts.len() {
                let (t0, v0) = pts[i];
                let (t1, v1) = if i + 1 < pts.len() { pts[i + 1] } else { (pts[0].0 + TAU, pts[0].1) };
                spans.push((t0, t1, v0, v1));
            }
        } else {
            for w in pts.windows(2) {
                spans.push((w[0].0, w[1].0, w[0].1, w[1].1));
            }
        }
        let (ida, idb) = (a.faces[fa].id, b.faces[fb].id);
        for (t0, t1, v0, v1) in spans {
            // CUT-CONE (SR1627): near the cone's tip a section turns through next to no angle along its whole length: by length there.
            let short = if let Curve::Conic(_) | Curve::Torus(_) = c { t1 - t0 < 1.0 && c.point(t0).dist(c.point(t1)) <= tol.lin } else { t1 - t0 <= param_tol(c, tol) };
            if short {
                continue;
            }
            let m = c.point((t0 + t1) * 0.5);
            let (wa, wb) = (in_face(&geo[0][fa], m, tol)?, in_face(&geo[1][fb], m, tol)?);
            if wa == Where::Outside || wb == Where::Outside || (wa == Where::Boundary && wb == Where::Boundary) {
                continue;
            }
            let flows = (wa == Where::Boundary && flows_on(a, 0, fa, fb, &efaces[0], &cosurf, m, tol)) || (wb == Where::Boundary && flows_on(b, 1, fb, fa, &efaces[1], &cosurf, m, tol));
            if !flows && outward(&a.faces[fa], m)?.cross(outward(&b.faces[fb], m)?).mag() <= tol.ang {
                return Err(contact("tangent faces", 0, ida, idb));
            }
            if wa == Where::Boundary || wb == Where::Boundary {
                if v0 == u32::MAX {
                    return Err(contact("section along an edge", 0, ida, idb));
                }
                let (ki, fi, kb, fbd) = if wa == Where::Boundary { (1, fb, 0, fa) } else { (0, fa, 1, fb) };
                pend.push((ki, fi, kb, fbd, v0, v1, m));
                continue;
            }
            let name = section_name(ida, idb)?;
            let (v0, v1) = if v0 == u32::MAX {
                wv.push(WVert { p: c.point(t0), name, ids: [None, None] });
                ((wv.len() - 1) as u32, (wv.len() - 1) as u32)
            } else {
                (v0, v1)
            };
            let (t0, t1) = match c {
                Curve::Conic(c) => c.range(wv[v0 as usize].p, wv[v1 as usize].p, v0 == v1, tol),
                Curve::CylCyl(c) => c.range(wv[v0 as usize].p, wv[v1 as usize].p, v0 == v1, tol),
                Curve::ConeCyl(c) => c.range(wv[v0 as usize].p, wv[v1 as usize].p, v0 == v1, tol),
                Curve::Torus(c) => c.range(wv[v0 as usize].p, wv[v1 as usize].p, v0 == v1, tol),
                Curve::Ellipse { f, a, b } => Oval { f: *f, a: *a, b: *b }.range(wv[v0 as usize].p, wv[v1 as usize].p, v0 == v1, tol),
                _ => (t0, t1),
            };
            we.push(WEdge { curve: c.clone(), t0, t1, v: [v0, v1], name });
            sections.push((fa as u32, fb as u32, (we.len() - 1) as u32));
        }
    }

    // 5. Source edges split at their split points; a piece of B that is a piece of A is that piece.
    let mut pieces: [Vec<Vec<(u32, bool)>>; 2] = [Vec::new(), Vec::new()];
    let a_start = we.len();
    let mut a_end = we.len();
    for k in 0..2 {
        for (ei, e) in ops[k].edges.iter().enumerate() {
            let mut ts: Vec<(f64, u32)> = vec![(e.t0, vw[k][e.v[0] as usize])];
            let mut cuts: Vec<(f64, u32)> =
                splits.iter().filter(|s| s.k == k && s.edge == ei as u32).map(|s| (s.t, s.v)).collect();
            cuts.sort_by(by_first);
            ts.extend(cuts);
            ts.push((e.t1, vw[k][e.v[1] as usize]));
            let mut row = Vec::new();
            for w in ts.windows(2) {
                let piece = WEdge { curve: e.curve.clone(), t0: w[0].0, t1: w[1].0, v: [w[0].1, w[1].1], name: e.name };
                if k == 1 {
                    let pm = mid(&piece);
                    let same = (a_start..a_end).find(|&x| {
                        let q = &we[x];
                        let ends = q.v == piece.v || (q.v[0] == piece.v[1] && q.v[1] == piece.v[0]);
                        ends && mid(q).dist(pm) <= tol.lin
                    });
                    if let Some(x) = same {
                        let q = &we[x];
                        let tq = q.curve.tangent((q.t0 + q.t1) * 0.5).unwrap_or(Vec3::ZERO);
                        let tp = piece.curve.tangent((piece.t0 + piece.t1) * 0.5).unwrap_or(Vec3::ZERO);
                        row.push((x as u32, tq.dot(tp) < 0.0));
                        continue;
                    }
                }
                we.push(piece);
                row.push(((we.len() - 1) as u32, false));
            }
            pieces[k].push(row);
        }
        if k == 0 {
            a_end = we.len();
        }
    }

    // 4 (continued). Imprints: the existing piece each boundary span is; then every boundary piece of a co-surface
    // face whose midpoint lies inside the other face.
    let mut imps: [Vec<Vec<u32>>; 2] = [vec![Vec::new(); na], vec![Vec::new(); nb]];
    for (ki, fi, kb, fbd, v0, v1, m) in pend {
        let hit = bound_of(&fedges[kb][fbd], &pieces[kb]).into_iter().find(|&w| {
            let q = &we[w as usize];
            ((q.v[0] == v0 && q.v[1] == v1) || (q.v[0] == v1 && q.v[1] == v0)) && mid(q).dist(m) <= tol.lin
        });
        match hit {
            Some(w) => imps[ki][fi].push(w),
            None => {
                let (ida, idb) = if ki == 0 { (a.faces[fi].id, b.faces[fbd].id) } else { (a.faces[fbd].id, b.faces[fi].id) };
                return Err(contact("section along an edge", 0, ida, idb));
            }
        }
    }
    for &(fa, fb) in &cosurf {
        for (ki, fi, kb, fbd) in [(0usize, fa, 1usize, fb), (1, fb, 0, fa)] {
            for w in bound_of(&fedges[kb][fbd], &pieces[kb]) {
                if in_face(&geo[ki][fi], mid(&we[w as usize]), tol)? == Where::Inside {
                    imps[ki][fi].push(w);
                }
            }
        }
    }
    for l in imps.iter_mut().flatten() {
        l.sort_unstable();
        l.dedup();
    }

    // 5 (continued) and 6. Faces split by their sections and imprints; each sub-face classified and selected.
    let body = [Body::new(a, all_faces(a).into_iter())?, Body::new(b, all_faces(b).into_iter())?];
    let secs_of = |k: usize, fi: usize| -> Vec<u32> {
        sections.iter().filter(|s| if k == 0 { s.0 as usize == fi } else { s.1 as usize == fi }).map(|s| s.2).collect()
    };
    let subs_of = |k: usize, fi: usize, imps: &[u32]| {
        face_subs(ops[k], k, fi, &geo[k][fi], &fedges[k][fi], &pieces[k], &secs_of(k, fi), imps, &we, tol)
    };
    // Every sub-face with its decision (`select`'s answer for its class).
    let mut kept: Vec<Vec<(Sub, Option<bool>)>> = Vec::new();
    for k in 0..2 {
        for fi in 0..ops[k].faces.len() {
            let mut row = Vec::new();
            for s in subs_of(k, fi, &imps[k][fi])? {
                let c = classify(&body[1 - k], &s, ops[k], tol)?;
                row.push((s, select(op, k, c)));
            }
            kept.push(row);
        }
    }
    let slot = |k: usize, fi: usize| if k == 0 { fi } else { na + fi };
    // 6b. An imprint every kept use of which is by pieces of its own face (two sides, or both sides of a slit) is
    // erased, and the face re-split without it.
    loop {
        let mut redo: Vec<(usize, usize)> = Vec::new();
        for k in 0..2 {
            for fi in 0..ops[k].faces.len() {
                let mut keep_w = Vec::new();
                for &w in &imps[k][fi] {
                    let (mut own, mut other) = (0u32, 0u32);
                    for (s_slot, row) in kept.iter().enumerate() {
                        for (s, _) in row.iter().filter(|x| x.1.is_some()) {
                            let n = s.loops.iter().flatten().filter(|c| c.0 == w).count() as u32;
                            if s_slot == slot(k, fi) {
                                own += n;
                            } else {
                                other += n;
                            }
                        }
                    }
                    if !(own == 2 && other == 0) {
                        keep_w.push(w);
                    }
                }
                if keep_w.len() != imps[k][fi].len() {
                    imps[k][fi] = keep_w;
                    redo.push((k, fi));
                }
            }
        }
        if redo.is_empty() {
            break;
        }
        // A re-merged piece takes the decision of the pieces it is made of (their samples lie inside it), never a fresh
        // sample: its interior now holds the erased imprint, on the other solid's boundary by construction.
        for (k, fi) in redo {
            let old = core::mem::take(&mut kept[slot(k, fi)]);
            let mut row = Vec::new();
            for s in subs_of(k, fi, &imps[k][fi])? {
                let mut d = None;
                for (o, od) in &old {
                    if sub_holds(&s, o.sample, &we, tol)? {
                        d = Some(*od);
                        break;
                    }
                }
                let d = match d {
                    Some(d) => d,
                    None => select(op, k, classify(&body[1 - k], &s, ops[k], tol)?),
                };
                row.push((s, d));
            }
            kept[slot(k, fi)] = row;
        }
    }
    let mut kept: Vec<(Sub, bool)> = kept.into_iter().flatten().filter_map(|(s, d)| d.map(|f| (s, f))).collect();
    if kept.is_empty() {
        return Ok((Brep::new(), Regularised::default()));
    }
    // 6c (VUGMERGEEDGE, SR1348): regularise the topology. `own[w]`: the operand edges working edge w is a piece of,
    // each as (operand, its two source faces): an edge an operand had between two of its own faces.
    let mut own: Vec<Vec<(usize, u32, u32)>> = vec![Vec::new(); we.len()];
    for k in 0..2 {
        for (ei, row) in pieces[k].iter().enumerate() {
            if let &[f0, f1] = &efaces[k][ei][..] {
                for &(w, _) in row {
                    own[w as usize].push((k, f0, f1));
                }
            }
        }
    }
    let rung: Vec<u32> = (0..2).flat_map(|k| bound_of(rings[k], &pieces[k])).collect();
    let stats = regularise(&mut kept, &mut we, &mut own, &wv, &rung, tol)?;

    // 7. Sew and emit.
    let mut out = Brep::new();
    let mut vmap = vec![u32::MAX; wv.len()];
    let mut emap = vec![u32::MAX; we.len()];
    let mut uses: Vec<[u32; 2]> = Vec::new();
    let mut fsrc: Vec<(usize, u32)> = Vec::new();
    for (s, flip) in &kept {
        let mut loops: Vec<Vec<(u32, bool)>> = Vec::new();
        for l in &s.loops {
            let mut lp: Vec<(u32, bool)> = Vec::new();
            for &(w, rev) in l {
                let wi = w as usize;
                if emap[wi] == u32::MAX {
                    let e = &we[wi];
                    let mut vv = [0u32; 2];
                    for i in 0..2 {
                        let x = e.v[i] as usize;
                        if vmap[x] == u32::MAX {
                            vmap[x] = out.add_vertex(wv[x].name, wv[x].p);
                        }
                        vv[i] = vmap[x];
                    }
                    emap[wi] = out.add_edge(e.name, e.curve.clone(), e.t0, e.t1, vv[0], vv[1]);
                    uses.push([0, 0]);
                }
                lp.push((emap[wi], rev));
            }
            if *flip {
                lp.reverse();
                for c in &mut lp {
                    c.1 = !c.1;
                }
            }
            for &(e, r) in &lp {
                uses[e as usize][r as usize] += 1;
            }
            loops.push(lp);
        }
        let name = ops[s.k].faces[s.src as usize].name;
        let f = out.add_face(name, s.surface, s.reversed != *flip, s.uv, &loops);
        let src = Source::Operand { k: s.k as u8, of: Box::new(ops[s.k].faces[s.src as usize].src.clone()) };
        // SR1348: `also` lists every other part's source and every part's own `also`, each in its operand.
        let mut also: Vec<Source> = Vec::new();
        for &(k, fi) in core::iter::once(&(s.k, s.src)).chain(s.parts.iter()) {
            let sf = &ops[k].faces[fi as usize];
            if (k, fi) != (s.k, s.src) {
                also.push(Source::Operand { k: k as u8, of: Box::new(sf.src.clone()) });
            }
            also.extend(sf.also.iter().map(|x| Source::Operand { k: k as u8, of: Box::new(x.clone()) }));
        }
        also.sort();
        also.dedup();
        also.retain(|x| *x != src);
        out.faces[f as usize].src = src;
        out.faces[f as usize].also = also;
        fsrc.push((s.k, s.src));
    }
    for (e, u) in uses.iter().enumerate() {
        if u[0] + u[1] > 2 {
            return Err(Refusal::CoEdgeCount { edge: out.edges[e].id, uses: u[0] + u[1] });
        }
        if u[0] != 1 || u[1] != 1 {
            return Err(Refusal::NotClosed { edge: out.edges[e].id });
        }
    }

    // Shells: connected components over shared edges.
    let nf = out.faces.len();
    let mut parent: Vec<usize> = (0..nf).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut first = vec![usize::MAX; out.edges.len()];
    for fi in 0..nf {
        for lp in out.face_loops(fi as u32) {
            for &ce in &out.loops[lp as usize].coedges {
                let e = out.coedges[ce as usize].edge as usize;
                if first[e] == usize::MAX {
                    first[e] = fi;
                } else {
                    let (ra, rb) = (root(&mut parent, first[e]), root(&mut parent, fi));
                    parent[ra] = rb;
                }
            }
        }
    }
    let mut comps: Vec<(usize, Vec<u32>)> = Vec::new();
    for fi in 0..nf {
        let r = root(&mut parent, fi);
        match comps.iter_mut().find(|c| c.0 == r) {
            Some(c) => c.1.push(fi as u32),
            None => comps.push((r, vec![fi as u32])),
        }
    }
    let shells: Vec<u32> = comps.into_iter().map(|c| out.add_shell(c.1)).collect();
    manifold_vertices(&out, &ops, &wv, &vmap, &fsrc, tol)?;
    let mut vol = Vec::new();
    for &sh in &shells {
        vol.push(shell_volume(&out, sh)?);
    }
    let mut solids: Vec<Vec<u32>> = Vec::new();
    for (i, &sh) in shells.iter().enumerate() {
        if vol[i] > 0.0 {
            solids.push(vec![sh]);
        }
    }
    for (i, &sh) in shells.iter().enumerate() {
        if vol[i] > 0.0 {
            continue;
        }
        let f0 = out.shells[sh as usize].faces[0];
        let ce = out.loops[out.faces[f0 as usize].outer as usize].coedges[0];
        let p = out.vertices[out.edges[out.coedges[ce as usize].edge as usize].v[0] as usize].p;
        let mut home = None;
        for (si, s) in solids.iter().enumerate() {
            let body = Body::new(&out, out.shells[s[0] as usize].faces.iter().copied())?;
            if body.locate(p, tol)? == Located::In {
                home = Some(si);
                break;
            }
        }
        match home {
            Some(si) => solids[si].push(sh),
            None => return Err(Refusal::InsideOut { shell: sh }),
        }
    }
    for s in solids {
        out.add_solid(s);
    }
    validate(&out, tol)?;
    Ok((out, stats))
}

/// CUT-CURVED (SR1559): two faces on one cylinder where either is cut part way (a keyway's floor on another body's
/// face, a second keyway's wall on the first's); the road records only whole uv rectangles as co-surface.
pub const COSURFACE_CUT: &str = "coincident cut cylinder faces: a cut cylinder face lies on another body's cylinder face; \
                                 move one body off the other's surface by more than the tolerance, or cut before joining";

/// The sliver refusal's `what` (SR1337): the name and what to do.
pub const SLIVER: &str = "sliver thinner than the tolerance: make the offset zero or more than twice the tolerance";

/// A sub-face's class against the other solid (classify.rs `class_of`). SR1337: a sample ON a face of the other solid
/// that is not co-surface with the sub-face (their normals not parallel within Tol.ang) means every point of the
/// sub-face lies within Tol of that face: a sliver thinner than the tolerance, which no sample can classify. It
/// refuses `Contact` [`SLIVER`] (a: the first operand's face) rather than guess; the text says what a person does, since
/// doc_core carries it through verbatim.
fn classify(body: &Body, s: &Sub, mine: &Brep, tol: Tol) -> Result<Class, Refusal> {
    if let Located::On(f) = body.locate(s.sample, tol)? {
        let other = &body.b.faces[f as usize];
        if outward(other, s.sample)?.cross(s.normal).mag() > tol.ang {
            return Err(contact(SLIVER, s.k, mine.faces[s.src as usize].id, other.id));
        }
    }
    class_of(body, s.sample, s.normal, tol)
}

/// Whether point `p` (on the sub-face's surface) lies inside the sub-face: its loops in its plane frame by `where2`, or
/// its uv-rectangle.
fn sub_holds(s: &Sub, p: Vec3, we: &[WEdge], tol: Tol) -> Result<bool, Refusal> {
    match (s.surface, s.uv) {
        (Surface::Plane { f }, _) => {
            let sg = if s.reversed { -1.0 } else { 1.0 };
            let fr = Frame { o: f.o, x: f.x, y: f.y * sg, z: f.z * sg };
            let mut segs = Vec::new();
            for &(w, rev) in s.loops.iter().flatten() {
                let e = &we[w as usize];
                let (ta, tb) = if rev { (e.t1, e.t0) } else { (e.t0, e.t1) };
                segs.push(seg2(&fr, &e.curve, ta, tb)?);
            }
            Ok(where2(&segs, to2(&fr, p), tol)? == Where::Inside)
        }
        (Surface::Cylinder { .. }, _) if s.trim => split::cut_holds(s, p, we, tol),
        (Surface::Cylinder { .. }, Some(uv)) => Ok(in_face(&FaceGeo::Box { surface: s.surface, uv }, p, tol)? == Where::Inside),
        _ => Ok(false),
    }
}

/// SR1337: a result joined only at a vertex is not a manifold solid. A vertex two shells share, or one lying inside a
/// result face (plane or cylinder) or on the interior of a result edge that it does not bound, refuses
/// `Contact "solids meet at a vertex"` (a, b: the operand entities, the first operand's first).
fn manifold_vertices(out: &Brep, ops: &[&Brep; 2], wv: &[WVert], vmap: &[u32], fsrc: &[(usize, u32)], tol: Tol) -> Result<(), Refusal> {
    let mut from = vec![usize::MAX; out.vertices.len()];
    for (x, &v) in vmap.iter().enumerate() {
        if v != u32::MAX {
            from[v as usize] = x;
        }
    }
    let hit = |v: usize, other: Id| -> Refusal {
        match wv[from[v]].ids {
            [Some(x), Some(y)] => Refusal::Contact { what: "solids meet at a vertex", a: x, b: y },
            [Some(x), None] => contact("solids meet at a vertex", 0, x, other),
            [None, Some(y)] => contact("solids meet at a vertex", 1, y, other),
            [None, None] => contact("solids meet at a vertex", 0, out.vertices[v].id, other),
        }
    };
    // Per face: the vertices it bounds; per vertex: its shell.
    let mut fverts: Vec<Vec<u32>> = vec![Vec::new(); out.faces.len()];
    for (fi, fv) in fverts.iter_mut().enumerate() {
        for lp in out.face_loops(fi as u32) {
            for &ce in &out.loops[lp as usize].coedges {
                for v in out.edges[out.coedges[ce as usize].edge as usize].v {
                    if !fv.contains(&v) {
                        fv.push(v);
                    }
                }
            }
        }
    }
    let mut vshell = vec![u32::MAX; out.vertices.len()];
    for (si, sh) in out.shells.iter().enumerate() {
        for &f in &sh.faces {
            for &v in &fverts[f as usize] {
                let s = &mut vshell[v as usize];
                if *s == u32::MAX {
                    *s = si as u32;
                } else if *s != si as u32 {
                    return Err(hit(v as usize, out.vertices[v as usize].id));
                }
            }
        }
    }
    for (vi, v) in out.vertices.iter().enumerate() {
        for (fi, f) in out.faces.iter().enumerate() {
            if fverts[fi].contains(&(vi as u32)) || !matches!(f.surface, Surface::Plane { .. } | Surface::Cylinder { .. }) {
                continue;
            }
            if f.surface.distance(v.p) > tol.lin || !contains(&face_box(out, fi as u32, tol), v.p) {
                continue;
            }
            let g = face_geo(out, fi as u32)?;
            if matches!(g, FaceGeo::Other) {
                continue;
            }
            if in_face(&g, v.p, tol)? == Where::Inside {
                let (k, s) = fsrc[fi];
                return Err(hit(vi, ops[k].faces[s as usize].id));
            }
        }
        for e in &out.edges {
            if e.v.contains(&(vi as u32)) || curve_dist(&e.curve, v.p) > tol.lin {
                continue;
            }
            let t = edge_param(&e.curve, e.t0, v.p);
            let (p0, p1) = (out.vertices[e.v[0] as usize].p, out.vertices[e.v[1] as usize].p);
            if t > e.t0 && t < e.t1 && v.p.dist(p0) > tol.lin && v.p.dist(p1) > tol.lin {
                return Err(hit(vi, e.id));
            }
        }
    }
    Ok(())
}
