//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core booleans (VUG-BREP-2, LEDGER SR481): `union`, `difference`
//! and `intersection` of two solids whose meeting faces are planes and cylinders, every other case refused by name.
//!
//! The road, in order (each step's refusal is the answer; nothing is nudged):
//! 0. Both operands validate. Working vertices: the first operand's, then the second's; a vertex of the second
//!    within Tol.lin of one of the first IS that vertex (VUGCOINCIDENT, LEDGER SR1337).
//! 1. Face pairs whose boxes overlap go through THE closed-form table, `surface::intersect` (`NotClosedForm` by pair
//!    name propagates). A co-surface pair (SR1337) is recorded, not refused: two faces on one plane (either normal),
//!    or two cylinder uv-rectangles on one cylinder that touch along a circle or share their u-range; another
//!    co-surface cylinder pair refuses `Contact "partial overlap of coincident cylinder faces"`, a cone / sphere /
//!    torus pair `Contact "coincident cone, sphere or torus faces"`. An ellipse or a section on a cone / sphere /
//!    torus face refuses `Unsupported`.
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
//!    full-span iso lines into its uv grid, each side of a cell the chain of pieces along it; an untouched face is
//!    copied.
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
//!      | co-cylinder faces with their seams on different generators     | two side faces    | VUG-BREP-MERGE-SEAMS       |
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
    outward, plane_frame, seg2, start_angle, to2, where2,
};
use crate::curve::{Curve, Frame};
use geom_core::{
    Circle2, CircleCircle, CirclePlane, Line, Line2, LineCircle, LineCylinder, LinePlane, Plane, Tol, Vec2, Vec3,
    circle_circle2, circle_plane, line_circle2, line_cylinder, line_plane,
};
use crate::mass::shell_volume;
use crate::names::Source;
use crate::surface::{Intersection, Surface, intersect};
use crate::topo::{Brep, Face, Id, Name, OpKind, Role, UvBox};
use crate::validate::validate;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::f64::consts::{PI, TAU};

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
    let sag = e.curve.max_radius().map_or(0.0, |r| r * (1.0 - libm::cos(PI / 32.0)));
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

/// How a curve meets a surface.
enum Meet {
    /// The curve lies on the surface.
    On,
    /// Curve parameters, each with `true` when the touch is tangent.
    At(Vec<(f64, bool)>),
}

/// Edge curve x surface in closed form: line / plane, line / cylinder, circle / plane, and circle / cylinder through
/// `surface::intersect` (the circle read as the cylinder of its own axis).
fn curve_surface(c: &Curve, s: &Surface, tol: Tol) -> Result<Meet, Refusal> {
    match (c, s) {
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
    split: &[Vec3],
    tol: Tol,
) -> Result<Vec<f64>, Refusal> {
    let e = &src.edges[ei];
    let face = &oth.faces[fo];
    let mut out = Vec::new();
    if let Meet::At(ts) = curve_surface(&e.curve, &face.surface, tol)? {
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
        _ => f64::INFINITY,
    }
}

fn curve_param(c: &Curve, p: Vec3) -> f64 {
    match c {
        Curve::Line { o, dir } => (p - *o).dot(*dir),
        Curve::Circle { f, .. } => {
            let (x, y, _) = f.local(p);
            wrap(libm::atan2(y, x))
        }
        _ => 0.0,
    }
}

/// The parameter of a point on an edge's curve, in the edge's own range (a circle's angle unwrapped from t0).
fn edge_param(c: &Curve, t0: f64, p: Vec3) -> f64 {
    match c {
        Curve::Circle { .. } => t0 + wrap(curve_param(c, p) - t0),
        _ => curve_param(c, p),
    }
}

fn param_tol(c: &Curve, tol: Tol) -> f64 {
    match c {
        Curve::Circle { r, .. } => tol.lin / *r,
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

/// Where two edge curves cross (lines and circles; any other curve kind: none, as `curve_dist` reads them).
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
        _ => Ok(Vec::new()),
    }
}

/// A co-surface face pair the road settles (SR1337), or the refusal by name: two faces on one plane; two cylinder
/// uv-rectangles on one cylinder whose axial overlap is at most Tol.lin (they touch along a circle) or whose u-ranges
/// are the same set in a common frame (full / full with the seams on one generator, or equal partial ranges).
fn cosurface(fa: &Face, fb: &Face, tol: Tol) -> Result<(), Refusal> {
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
        _ => refuse("coincident cone, sphere or torus faces"),
    }
}

/// The boundary pieces (working edges) of a face, from its edges' piece rows.
fn bound_of(fedges: &[u32], pieces: &[Vec<(u32, bool)>]) -> Vec<u32> {
    fedges.iter().flat_map(|&e| pieces[e as usize].iter().map(|p| p.0)).collect()
}

fn mid(w: &WEdge) -> Vec3 {
    w.curve.point((w.t0 + w.t1) * 0.5)
}

/// The sub-faces of operand `k`'s face `fi`, split by its sections and imprints.
#[allow(clippy::too_many_arguments)]
fn face_subs(
    src: &Brep,
    k: usize,
    fi: usize,
    g: &FaceGeo,
    fedges: &[u32],
    pieces: &[Vec<(u32, bool)>],
    secs: &[u32],
    imps: &[u32],
    we: &[WEdge],
    tol: Tol,
) -> Result<Vec<Sub>, Refusal> {
    let face = &src.faces[fi];
    let mut subs = Vec::new();
    let pierced = fedges.iter().any(|&e| pieces[e as usize].len() > 1);
    if secs.is_empty() && imps.is_empty() && !pierced {
        let mut loops = Vec::new();
        for lp in src.face_loops(fi as u32) {
            let l: Vec<(u32, bool)> = src.loops[lp as usize]
                .coedges
                .iter()
                .map(|&ce| {
                    let c = src.coedges[ce as usize];
                    let (w, against) = pieces[c.edge as usize][0];
                    (w, c.reversed != against)
                })
                .collect();
            loops.push(l);
        }
        let (sample, normal) = match g {
            FaceGeo::Planar { f, segs } => (from2(f, inner_point(segs, tol)?), f.z),
            FaceGeo::Box { surface, uv } => {
                let (um, vm) = ((uv.u0 + uv.u1) * 0.5, (uv.v0 + uv.v1) * 0.5);
                let sgn = if face.reversed { -1.0 } else { 1.0 };
                (surface.point(um, vm), surface.normal(um, vm)? * sgn)
            }
            FaceGeo::Other => return Err(Refusal::Unsupported("trimmed curved face")),
        };
        subs.push(Sub { k, src: fi as u32, surface: face.surface, reversed: face.reversed, uv: face.uv, loops, sample, normal, parts: Vec::new() });
        return Ok(subs);
    }
    let bound = bound_of(fedges, pieces);
    let mut extra: Vec<u32> = secs.iter().chain(imps.iter()).copied().collect();
    extra.sort_unstable();
    extra.dedup();
    extra.retain(|w| !bound.contains(w));
    match (face.surface, face.uv) {
        (Surface::Plane { .. }, _) => split_planar(src, k, fi, &bound, &extra, we, g, tol, &mut subs)?,
        (Surface::Cylinder { .. }, Some(_)) => split_cylinder(src, k, fi, &bound, &extra, we, tol, &mut subs)?,
        _ => return Err(Refusal::Unsupported("split of a cone, sphere or torus face")),
    }
    Ok(subs)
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
            match intersect(sa, sb, tol)? {
                Intersection::Empty => {}
                Intersection::Coincident => {
                    cosurface(&a.faces[fa], &b.faces[fb], tol)?;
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
                        if let Curve::Ellipse { .. } = c {
                            return Err(Refusal::Unsupported("oblique section of a curved face"));
                        }
                        if !ok(sa) || !ok(sb) {
                            return Err(Refusal::Unsupported("section on a cone, sphere or torus face"));
                        }
                        sects.push((fa, fb, c));
                    }
                    met[fa][fb] = true;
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
                for t in edge_meets(src, ei, k, oth, fo, &geo[o][fo], &at, tol)? {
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
        if let Curve::Circle { .. } = c {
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
            if t1 - t0 <= param_tol(c, tol) {
                continue;
            }
            let m = c.point((t0 + t1) * 0.5);
            let (wa, wb) = (in_face(&geo[0][fa], m, tol)?, in_face(&geo[1][fb], m, tol)?);
            if wa == Where::Outside || wb == Where::Outside || (wa == Where::Boundary && wb == Where::Boundary) {
                continue;
            }
            if outward(&a.faces[fa], m)?.cross(outward(&b.faces[fb], m)?).mag() <= tol.ang {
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
    let stats = regularise(&mut kept, &mut we, &mut own, &wv, tol)?;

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

/// A planar face split by a 2D dart arrangement of its edge pieces and sections.
#[allow(clippy::too_many_arguments)]
fn split_planar(
    src: &Brep,
    k: usize,
    fi: usize,
    bound: &[u32],
    secs: &[u32],
    we: &[WEdge],
    g: &FaceGeo,
    tol: Tol,
    subs: &mut Vec<Sub>,
) -> Result<(), Refusal> {
    let face = &src.faces[fi];
    let fr = plane_frame(face).ok_or(Refusal::BadRef { what: "planar split of a curved face" })?;
    let ws: Vec<u32> = bound.iter().chain(secs.iter()).copied().collect();
    let nd = ws.len() * 2;
    // Dart 2i runs piece i forward, 2i + 1 backward; the twin of d is d ^ 1.
    let mut segs: Vec<Seg2> = Vec::with_capacity(nd);
    let mut from: Vec<u32> = Vec::with_capacity(nd);
    for d in 0..nd {
        let w = &we[ws[d / 2] as usize];
        let fwd = d % 2 == 0;
        let (ta, tb) = if fwd { (w.t0, w.t1) } else { (w.t1, w.t0) };
        segs.push(seg2(&fr, &w.curve, ta, tb)?);
        from.push(if fwd { w.v[0] } else { w.v[1] });
    }
    // Outgoing darts per vertex, sorted counter-clockwise by the tangent angle at their start.
    let mut outd: Vec<(u32, f64, usize)> = (0..nd).map(|d| (from[d], start_angle(&segs[d]), d)).collect();
    outd.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.partial_cmp(&y.1).unwrap_or(Ordering::Equal)));
    let (mut pos, mut gs, mut gl) = (vec![0usize; nd], vec![0usize; nd], vec![0usize; nd]);
    let mut i = 0;
    while i < nd {
        let mut j = i;
        while j < nd && outd[j].0 == outd[i].0 {
            j += 1;
        }
        for x in i..j {
            if x + 1 < j && outd[x + 1].1 - outd[x].1 <= tol.ang {
                return Err(contact("tangent curves meet", k, face.id, face.id));
            }
            pos[outd[x].2] = x;
            gs[outd[x].2] = i;
            gl[outd[x].2] = j - i;
        }
        if j - i > 1 && outd[i].1 + TAU - outd[j - 1].1 <= tol.ang {
            return Err(contact("tangent curves meet", k, face.id, face.id));
        }
        i = j;
    }
    // next(d): the outgoing dart just clockwise of d's twin at d's head (the region stays on the left).
    let next = |d: usize| -> usize {
        let t = d ^ 1;
        let (p, s, l) = (pos[t], gs[t], gl[t]);
        outd[s + (p - s + l - 1) % l].2
    };
    let mut seen = vec![false; nd];
    let mut cycles: Vec<Vec<usize>> = Vec::new();
    for d0 in 0..nd {
        if seen[d0] {
            continue;
        }
        let mut cyc = Vec::new();
        let mut d = d0;
        while !seen[d] {
            seen[d] = true;
            cyc.push(d);
            d = next(d);
        }
        if d != d0 {
            return Err(Refusal::BadRef { what: "boolean arrangement cycle" });
        }
        cycles.push(cyc);
    }
    let cseg = |c: &Vec<usize>| -> Vec<Seg2> { c.iter().map(|&d| segs[d]).collect() };
    let areas: Vec<f64> = cycles.iter().map(|c| area2(&cseg(c))).collect();
    let pos_c: Vec<usize> = (0..cycles.len()).filter(|&c| areas[c] > 0.0).collect();
    // Each negative cycle (a component's boundary) joins the smallest positive cycle that strictly contains it.
    let mut holes: Vec<Vec<usize>> = vec![Vec::new(); cycles.len()];
    for c in 0..cycles.len() {
        if areas[c] >= 0.0 {
            continue;
        }
        let q = segs[cycles[c][0]].start();
        let mut best: Option<usize> = None;
        for &p in &pos_c {
            if where2(&cseg(&cycles[p]), q, tol)? == Where::Inside && best.map_or(true, |bp| areas[p] < areas[bp]) {
                best = Some(p);
            }
        }
        if let Some(p) = best {
            holes[p].push(c);
        }
    }
    for &p in &pos_c {
        let mut region = cseg(&cycles[p]);
        for &h in &holes[p] {
            region.extend(cseg(&cycles[h]));
        }
        let sample = from2(&fr, inner_point(&region, tol)?);
        match in_face(g, sample, tol)? {
            Where::Inside => {}
            Where::Outside => continue, // an original hole of the face
            Where::Boundary => return Err(contact("sub-face sample on a boundary", k, face.id, face.id)),
        }
        let lp = |c: usize| -> Vec<(u32, bool)> { cycles[c].iter().map(|&d| (ws[d / 2], d % 2 == 1)).collect() };
        let mut loops = vec![lp(p)];
        for &h in &holes[p] {
            loops.push(lp(h));
        }
        subs.push(Sub { k, src: fi as u32, surface: face.surface, reversed: face.reversed, uv: None, loops, sample, normal: fr.z, parts: Vec::new() });
    }
    Ok(())
}

/// A cylinder face (a uv-rectangle) split by full-span iso sections into its uv grid.
#[allow(clippy::too_many_arguments)]
fn split_cylinder(
    src: &Brep,
    k: usize,
    fi: usize,
    bound: &[u32],
    secs: &[u32],
    we: &[WEdge],
    tol: Tol,
    subs: &mut Vec<Sub>,
) -> Result<(), Refusal> {
    let face = &src.faces[fi];
    let (Surface::Cylinder { f, r }, Some(uv)) = (face.surface, face.uv) else {
        return Err(Refusal::BadRef { what: "cylinder split of another face" });
    };
    let s = face.surface;
    let tu = tol.lin / r;
    let mut us = vec![uv.u0, uv.u1];
    let mut vs = vec![uv.v0, uv.v1];
    for &w in secs {
        let e = &we[w as usize];
        match &e.curve {
            Curve::Circle { f: cf, r: cr } if cf.z.cross(f.z).mag() <= tol.ang && libm::fabs(*cr - r) <= tol.lin => {
                if libm::fabs(libm::fabs(e.t1 - e.t0) - (uv.u1 - uv.u0)) > tu {
                    return Err(Refusal::Unsupported("partial cut across a curved face"));
                }
                vs.push((cf.o - f.o).dot(f.z));
            }
            Curve::Line { o, dir } if dir.cross(f.z).mag() <= tol.ang => {
                let (x, y, _) = f.local(*o);
                let mut u = libm::atan2(y, x);
                while u < uv.u0 - tu {
                    u += TAU;
                }
                while u >= uv.u0 + TAU - tu {
                    u -= TAU;
                }
                let za = (e.curve.point(e.t0) - f.o).dot(f.z);
                let zb = (e.curve.point(e.t1) - f.o).dot(f.z);
                if libm::fabs(za.min(zb) - uv.v0) > tol.lin || libm::fabs(za.max(zb) - uv.v1) > tol.lin {
                    return Err(Refusal::Unsupported("partial cut across a curved face"));
                }
                us.push(u);
            }
            _ => return Err(Refusal::Unsupported("oblique cut on a curved face")),
        }
    }
    let lvl = |v: &mut Vec<f64>, t: f64| {
        v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
        v.dedup_by(|x, y| libm::fabs(*x - *y) <= t);
    };
    lvl(&mut us, tu);
    lvl(&mut vs, tol.lin);
    let cand: Vec<u32> = bound.iter().chain(secs.iter()).copied().collect();
    let sgn = if face.reversed { -1.0 } else { 1.0 };
    for j in 0..vs.len() - 1 {
        for i in 0..us.len() - 1 {
            let (u0, u1, v0, v1) = (us[i], us[i + 1], vs[j], vs[j + 1]);
            let lp = cell_loop(s, uv, UvBox { u0, u1, v0, v1 }, face.reversed, &cand, we, tol)?;
            let (um, vm) = ((u0 + u1) * 0.5, (v0 + v1) * 0.5);
            subs.push(Sub {
                k,
                src: fi as u32,
                surface: s,
                reversed: face.reversed,
                uv: Some(UvBox { u0, u1, v0, v1 }),
                loops: vec![lp],
                sample: s.point(um, vm),
                normal: s.normal(um, vm)? * sgn,
                parts: Vec::new(),
            });
        }
    }
    Ok(())
}

/// THE loop of a cylinder face's uv cell `cell` (VUGMERGEEDGE, LEDGER SR1348: moved out of `split_cylinder` unchanged,
/// so the merge of two co-cylinder faces in step 6c builds its loop the same way): counter-clockwise about S_u x S_v,
/// +u, +v, -u, -v, each side the chain of pieces of `cand` along it; reversed with the face. `uv` is the face's own
/// box (its u0 anchors the angle of a piece).
fn cell_loop(s: Surface, uv: UvBox, cell: UvBox, reversed: bool, cand: &[u32], we: &[WEdge], tol: Tol) -> Result<Vec<(u32, bool)>, Refusal> {
    let Surface::Cylinder { f, r } = s else { return Err(Refusal::BadRef { what: "cylinder cell of another surface" }) };
    let tu = tol.lin / r;
    let side = |ua: f64, va: f64, ub: f64, vb: f64| -> Result<Vec<(u32, bool)>, Refusal> {
        let along_u = libm::fabs(vb - va) <= tol.lin;
        let mut hits: Vec<(f64, u32, bool)> = Vec::new();
        let mut total = 0.0;
        for &w in cand {
            let e = &we[w as usize];
            let tm = (e.t0 + e.t1) * 0.5;
            let pm = e.curve.point(tm);
            if s.distance(pm) > tol.lin {
                continue;
            }
            let (x, y, c) = f.local(pm);
            let mut u = libm::atan2(y, x);
            while u < uv.u0 - tu {
                u += TAU;
            }
            while u >= uv.u0 + TAU - tu {
                u -= TAU;
            }
            let (key, dir, len) = if along_u {
                let (lo, hi) = (ua.min(ub), ua.max(ub));
                if !matches!(e.curve, Curve::Circle { .. }) || libm::fabs(c - va) > tol.lin || !(u > lo && u < hi) {
                    continue;
                }
                ((u - ua) * (ub - ua).signum(), s.du(u, va) * (ub - ua).signum(), (e.t1 - e.t0) * r)
            } else {
                let du = wrap(u - ua);
                let (lo, hi) = (va.min(vb), va.max(vb));
                if !matches!(e.curve, Curve::Line { .. }) || !(du <= tu || du >= TAU - tu) || !(c > lo && c < hi) {
                    continue;
                }
                ((c - va) * (vb - va).signum(), f.z * (vb - va).signum(), e.t1 - e.t0)
            };
            let tg = e.curve.tangent(tm).unwrap_or(Vec3::ZERO);
            hits.push((key, w, tg.dot(dir) < 0.0));
            total += len;
        }
        let want = if along_u { libm::fabs(ub - ua) * r } else { libm::fabs(vb - va) };
        if hits.is_empty() || libm::fabs(total - want) > tol.lin * (hits.len() + 1) as f64 {
            return Err(Refusal::Unsupported("pierced curved face boundary off the cut grid"));
        }
        hits.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(Ordering::Equal));
        Ok(hits.into_iter().map(|h| (h.1, h.2)).collect())
    };
    let (u0, u1, v0, v1) = (cell.u0, cell.u1, cell.v0, cell.v1);
    let mut lp = side(u0, v0, u1, v0)?;
    lp.extend(side(u1, v0, u1, v1)?);
    lp.extend(side(u1, v1, u0, v1)?);
    lp.extend(side(u0, v1, u0, v0)?);
    if reversed {
        lp.reverse();
        for c in &mut lp {
            c.1 = !c.1;
        }
    }
    Ok(lp)
}

// ---- 6c: regularise (VUGMERGEEDGE, LEDGER SR1348) ----

/// The sign of a sub's effective orientation (`reversed != flip`).
fn sgn(reversed: bool) -> f64 {
    if reversed { -1.0 } else { 1.0 }
}

/// A sub's loops as step 7 emits them: a flipped sub's loops reversed with every co-edge's sense toggled.
fn oriented(s: &Sub, flip: bool) -> Vec<Vec<(u32, bool)>> {
    if !flip {
        return s.loops.clone();
    }
    s.loops
        .iter()
        .map(|l| {
            let mut l = l.clone();
            l.reverse();
            for c in &mut l {
                c.1 = !c.1;
            }
            l
        })
        .collect()
}

/// The (start, end) working vertex of a loop entry.
fn entry_ends(we: &[WEdge], c: (u32, bool)) -> (u32, u32) {
    let e = &we[c.0 as usize];
    if c.1 { (e.v[1], e.v[0]) } else { (e.v[0], e.v[1]) }
}

/// The working edges a sub's loops use, sorted, no repeats.
fn edges_of(s: &Sub) -> Vec<u32> {
    let mut e: Vec<u32> = s.loops.iter().flatten().map(|c| c.0).collect();
    e.sort_unstable();
    e.dedup();
    e
}

/// Whether a sub holds part (operand k, source face f).
fn holds(s: &Sub, k: usize, f: u32) -> bool {
    (s.k, s.src) == (k, f) || s.parts.contains(&(k, f))
}

/// Step 6c: regularise the kept sub-faces to a fixed point. Each pass runs (B) then (A) over candidates found at its
/// start, each sub and each edge at most once; the loop ends on the first pass that changes nothing. Every productive
/// pass removes at least one used working edge, so it ends within (used edges + 1) passes; past that it refuses
/// rather than stop silently (unreachable by that count).
fn regularise(
    kept: &mut Vec<(Sub, bool)>,
    we: &mut Vec<WEdge>,
    own: &mut Vec<Vec<(usize, u32, u32)>>,
    wv: &[WVert],
    tol: Tol,
) -> Result<Regularised, Refusal> {
    let used: Vec<u32> = {
        let mut e: Vec<u32> = kept.iter().flat_map(|(s, _)| s.loops.iter().flatten().map(|c| c.0)).collect();
        e.sort_unstable();
        e.dedup();
        e
    };
    let mut st = Regularised::default();
    loop {
        st.passes += 1;
        if st.passes as usize > used.len() + 1 {
            return Err(Refusal::BadRef { what: "boolean regularise did not settle" });
        }
        let b = merge_faces(kept, we, own, tol);
        let a = merge_edges(kept, we, own, wv, tol);
        st.faces += b;
        st.edges += a;
        if a + b == 0 {
            break;
        }
    }
    Ok(st)
}

/// (B) one pass: every pair of kept subs that share an edge and pass `merge_pair` becomes one sub (pairs disjoint).
fn merge_faces(kept: &mut Vec<(Sub, bool)>, we: &[WEdge], own: &[Vec<(usize, u32, u32)>], tol: Tol) -> u32 {
    let n = kept.len();
    let es: Vec<Vec<u32>> = kept.iter().map(|(s, _)| edges_of(s)).collect();
    let mut count = vec![0u32; we.len()];
    for (s, _) in kept.iter() {
        for c in s.loops.iter().flatten() {
            count[c.0 as usize] += 1;
        }
    }
    let mut busy = vec![false; n];
    let mut done: Vec<(usize, usize, Sub)> = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            if busy[i] || busy[j] {
                continue;
            }
            let shared: Vec<u32> = es[i].iter().filter(|w| es[j].binary_search(w).is_ok()).copied().collect();
            if shared.is_empty() {
                continue;
            }
            if let Some(m) = merge_pair(&kept[i], &kept[j], &shared, &count, we, own, tol) {
                busy[i] = true;
                busy[j] = true;
                done.push((i, j, m));
            }
        }
    }
    let merged = done.len() as u32;
    if merged == 0 {
        return 0;
    }
    let mut gone = vec![false; n];
    for (i, j, m) in done {
        kept[i] = (m, false);
        gone[j] = true;
    }
    let mut x = 0;
    kept.retain(|_| {
        x += 1;
        !gone[x - 1]
    });
    merged
}

/// (B) for one pair: the merged sub, or None where the pair is not merged (the module doc's table names each case).
#[allow(clippy::too_many_arguments)]
fn merge_pair(
    a: &(Sub, bool),
    b: &(Sub, bool),
    shared: &[u32],
    count: &[u32],
    we: &[WEdge],
    own: &[Vec<(usize, u32, u32)>],
    tol: Tol,
) -> Option<Sub> {
    // An operand's own edge between two of its own faces, one in each sub, stays (its topology: a sketch line the person
    // split; extrude and revolve keep it too).
    for &w in shared {
        for &(k, f0, f1) in &own[w as usize] {
            if (holds(&a.0, k, f0) && holds(&b.0, k, f1)) || (holds(&a.0, k, f1) && holds(&b.0, k, f0)) {
                return None;
            }
        }
    }
    // Each shared edge is used by exactly these two faces, once each (an edge more faces meet is not this pair's).
    for &w in shared {
        let once = |s: &Sub| s.loops.iter().flatten().filter(|c| c.0 == w).count() == 1;
        if count[w as usize] != 2 || !once(&a.0) || !once(&b.0) {
            return None;
        }
    }
    let ((p, fp), (q, fq)) = if (a.0.k, a.0.src) <= (b.0.k, b.0.src) { ((&a.0, a.1), (&b.0, b.1)) } else { ((&b.0, b.1), (&a.0, a.1)) };
    let (rp, rq) = (p.reversed != fp, q.reversed != fq);
    let mut parts: Vec<(usize, u32)> = p.parts.iter().chain(q.parts.iter()).copied().chain(core::iter::once((q.k, q.src))).collect();
    parts.sort_unstable();
    parts.dedup();
    if !matches!(intersect(&p.surface, &q.surface, tol), Ok(Intersection::Coincident)) {
        return None;
    }
    match (p.surface, q.surface, p.uv, q.uv) {
        (Surface::Plane { f }, Surface::Plane { f: g }, _, _) => {
            if (f.z * sgn(rp)).dot(g.z * sgn(rq)) <= 0.0 {
                return None;
            }
            // Every entry of both but the shared ones, followed vertex to vertex.
            let ents: Vec<(u32, bool)> =
                oriented(p, fp).into_iter().chain(oriented(q, fq)).flatten().filter(|c| !shared.contains(&c.0)).collect();
            let starts: Vec<u32> = ents.iter().map(|c| entry_ends(we, *c).0).collect();
            for i in 0..starts.len() {
                if starts[..i].contains(&starts[i]) {
                    return None; // a pinch: two co-edges leave one vertex
                }
            }
            let mut seen = vec![false; ents.len()];
            let mut cycles: Vec<Vec<(u32, bool)>> = Vec::new();
            for i0 in 0..ents.len() {
                if seen[i0] {
                    continue;
                }
                let mut cyc = Vec::new();
                let mut i = i0;
                while !seen[i] {
                    seen[i] = true;
                    cyc.push(ents[i]);
                    let end = entry_ends(we, ents[i]).1;
                    i = starts.iter().position(|&s| s == end)?;
                }
                if i != i0 {
                    return None;
                }
                cycles.push(cyc);
            }
            let s = sgn(rp);
            let fr = Frame { o: f.o, x: f.x, y: f.y * s, z: f.z * s };
            let mut outer: Option<Vec<(u32, bool)>> = None;
            let mut holes = Vec::new();
            for c in cycles {
                let mut segs = Vec::new();
                for &(w, rev) in &c {
                    let e = &we[w as usize];
                    let (ta, tb) = if rev { (e.t1, e.t0) } else { (e.t0, e.t1) };
                    segs.push(seg2(&fr, &e.curve, ta, tb).ok()?);
                }
                let ar = area2(&segs);
                if ar > 0.0 && outer.is_none() {
                    outer = Some(c);
                } else if ar < 0.0 {
                    holes.push(c);
                } else {
                    return None;
                }
            }
            let mut loops = vec![outer?];
            loops.extend(holes);
            Some(Sub { k: p.k, src: p.src, surface: p.surface, reversed: rp, uv: None, loops, sample: p.sample, normal: p.normal, parts })
        }
        (Surface::Cylinder { f, r }, Surface::Cylinder { f: g, .. }, Some(up), Some(uq)) => {
            if f.z.dot(g.z) <= 0.0 || rp != rq || p.loops.len() != 1 || q.loops.len() != 1 {
                return None;
            }
            let tu = tol.lin / r;
            let (x, y, _) = f.local(q.surface.point(uq.u0, uq.v0));
            let d = wrap(libm::atan2(y, x) - up.u0);
            if !(d <= tu || d >= TAU - tu) || libm::fabs((up.u1 - up.u0) - (uq.u1 - uq.u0)) > tu {
                return None; // the u-ranges differ (seams on different generators, or other partial ranges)
            }
            let z = |v: f64| (g.o + g.z * v - f.o).dot(f.z);
            let (q0, q1) = (z(uq.v0), z(uq.v1));
            let (v0, v1) = if libm::fabs(q0 - up.v1) <= tol.lin {
                (up.v0, q1)
            } else if libm::fabs(q1 - up.v0) <= tol.lin {
                (q0, up.v1)
            } else {
                return None; // not adjacent in v (u-adjacent pieces across a line are not merged)
            };
            let bx = UvBox { u0: up.u0, u1: up.u1, v0, v1 };
            let mut cand: Vec<u32> = p.loops.iter().chain(q.loops.iter()).flatten().map(|c| c.0).filter(|w| !shared.contains(w)).collect();
            cand.sort_unstable();
            cand.dedup();
            let lp = cell_loop(p.surface, bx, bx, rp, &cand, we, tol).ok()?;
            if cand.iter().any(|w| !lp.iter().any(|c| c.0 == *w)) {
                return None;
            }
            Some(Sub { k: p.k, src: p.src, surface: p.surface, reversed: rp, uv: Some(bx), loops: vec![lp], sample: p.sample, normal: p.normal, parts })
        }
        _ => None,
    }
}

/// Two working edges on one line or one circle (each one's ends and middle on the other's curve, by Tol.lin).
fn same_curve(e1: &WEdge, e2: &WEdge, tol: Tol) -> bool {
    match (&e1.curve, &e2.curve) {
        (Curve::Line { .. }, Curve::Line { .. }) | (Curve::Circle { .. }, Curve::Circle { .. }) => {}
        _ => return false,
    }
    let pts = |e: &WEdge| [e.curve.point(e.t0), e.curve.point((e.t0 + e.t1) * 0.5), e.curve.point(e.t1)];
    pts(e2).iter().all(|p| curve_dist(&e1.curve, *p) <= tol.lin) && pts(e1).iter().all(|p| curve_dist(&e2.curve, *p) <= tol.lin)
}

/// The edge `w1` and `w2` (meeting at `v`) make, on w1's curve and with its name: p -> q when w1 runs p -> v, else
/// q -> p. A line's far parameter is q's on w1's line; a circle's runs on by w2's span, so two arcs that meet again
/// close into one edge p -> p of span TAU. None when an end misses its vertex by more than Tol.lin.
fn joined(we: &[WEdge], wv: &[WVert], w1: u32, w2: u32, v: u32, tol: Tol) -> Option<WEdge> {
    let (e1, e2) = (&we[w1 as usize], &we[w2 as usize]);
    let p = if e1.v[1] == v { e1.v[0] } else { e1.v[1] };
    let q = if e2.v[0] == v { e2.v[1] } else { e2.v[0] };
    let span = e2.t1 - e2.t0;
    let line = matches!(e1.curve, Curve::Line { .. });
    let (t0, t1, vv) = if e1.v[1] == v {
        (e1.t0, if line { curve_param(&e1.curve, wv[q as usize].p) } else { e1.t1 + span }, [p, q])
    } else {
        (if line { curve_param(&e1.curve, wv[q as usize].p) } else { e1.t0 - span }, e1.t1, [q, p])
    };
    if !(t1 > t0) {
        return None;
    }
    if e1.curve.point(t0).dist(wv[vv[0] as usize].p) > tol.lin || e1.curve.point(t1).dist(wv[vv[1] as usize].p) > tol.lin {
        return None;
    }
    Some(WEdge { curve: e1.curve.clone(), t0, t1, v: vv, name: e1.name })
}

/// One loop with every (w1, w2) pair adjacent in it replaced by (nw, w1's sense); None when an occurrence of either
/// is not in such a pair. Also returns the number of pairs replaced.
fn splice(l: &[(u32, bool)], w1: u32, w2: u32, nw: u32) -> Option<(Vec<(u32, bool)>, usize)> {
    let n = l.len();
    let mut first: Vec<usize> = Vec::new();
    let mut second: Vec<usize> = Vec::new();
    for i in 0..n {
        if l[i].0 != w1 {
            continue;
        }
        let j = if l[(i + 1) % n].0 == w2 && !second.contains(&((i + 1) % n)) {
            (i + 1) % n
        } else if l[(i + n - 1) % n].0 == w2 && !second.contains(&((i + n - 1) % n)) {
            (i + n - 1) % n
        } else {
            return None;
        };
        first.push(i);
        second.push(j);
    }
    if l.iter().filter(|c| c.0 == w2).count() != second.len() {
        return None;
    }
    let out = (0..n).filter(|k| !second.contains(k)).map(|k| if first.contains(&k) { (nw, l[k].1) } else { l[k] }).collect();
    Some((out, first.len()))
}

/// (A) one pass: every working vertex two edges of one curve meet at, both bounding the same two faces, is removed
/// and its edges become one (each edge in at most one merge per pass).
fn merge_edges(kept: &mut [(Sub, bool)], we: &mut Vec<WEdge>, own: &mut Vec<Vec<(usize, u32, u32)>>, wv: &[WVert], tol: Tol) -> u32 {
    let mut subs_of: Vec<Vec<usize>> = vec![Vec::new(); we.len()];
    for (i, (s, _)) in kept.iter().enumerate() {
        for c in s.loops.iter().flatten() {
            subs_of[c.0 as usize].push(i);
        }
    }
    let mut inc: Vec<Vec<u32>> = vec![Vec::new(); wv.len()];
    for w in 0..we.len() {
        if subs_of[w].is_empty() {
            continue;
        }
        for v in we[w].v {
            if !inc[v as usize].contains(&(w as u32)) {
                inc[v as usize].push(w as u32);
            }
        }
    }
    let mut touched = vec![false; we.len()];
    let mut jobs: Vec<(u32, u32, u32)> = Vec::new();
    for (v, ws) in inc.iter().enumerate() {
        if ws.len() != 2 {
            continue;
        }
        let (w1, w2) = (ws[0].min(ws[1]), ws[0].max(ws[1]));
        if touched[w1 as usize] || touched[w2 as usize] {
            continue;
        }
        let (e1, e2) = (&we[w1 as usize], &we[w2 as usize]);
        if e1.v[0] == e1.v[1] || e2.v[0] == e2.v[1] || subs_of[w1 as usize].len() != 2 || subs_of[w2 as usize].len() != 2 {
            continue;
        }
        let (mut a, mut b) = (subs_of[w1 as usize].clone(), subs_of[w2 as usize].clone());
        a.sort_unstable();
        b.sort_unstable();
        if a != b || !same_curve(e1, e2, tol) {
            continue;
        }
        touched[w1 as usize] = true;
        touched[w2 as usize] = true;
        jobs.push((w1, w2, v as u32));
    }
    let mut merged = 0;
    for (w1, w2, v) in jobs {
        let Some(ne) = joined(we, wv, w1, w2, v, tol) else { continue };
        let nw = we.len() as u32;
        let mut subs = subs_of[w1 as usize].clone();
        subs.dedup();
        let mut fresh: Vec<(usize, usize, Vec<(u32, bool)>)> = Vec::new();
        let mut pairs = 0;
        let mut ok = true;
        for &si in &subs {
            for (li, l) in kept[si].0.loops.iter().enumerate() {
                if !l.iter().any(|c| c.0 == w1 || c.0 == w2) {
                    continue;
                }
                match splice(l, w1, w2, nw) {
                    Some((nl, n)) => {
                        pairs += n;
                        fresh.push((si, li, nl));
                    }
                    None => ok = false,
                }
            }
        }
        if !ok || pairs != 2 {
            continue;
        }
        we.push(ne);
        let mut o = own[w1 as usize].clone();
        o.extend(own[w2 as usize].iter().copied());
        own.push(o);
        for (si, li, nl) in fresh {
            kept[si].0.loops[li] = nl;
        }
        merged += 1;
    }
    merged
}
