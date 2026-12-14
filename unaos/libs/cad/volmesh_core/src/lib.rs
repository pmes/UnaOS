// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: volmesh_core, the volume mesher the analysis cores solve on
//! (docs/dev/USERLAND/VUG.md; the sheet docs/dev/blueprint/vug.md; VUGVOLMESH, LEDGER SR1329).
//!
//! A tetrahedral mesh for analysis, first for the bodies the benchmarks need: single sweeps of a sketch profile.
//!
//! 1. [`triangulate`]: a quality 2D triangulation of a sketch_core [`Profile`] (outer loop and holes, lines and arcs):
//!    a constrained Delaunay triangulation refined by Ruppert's algorithm to a smallest angle of [`MIN_ANGLE_DEG`] and
//!    edges near a caller-given `h`. Every topological decision (point location, cavities, orientation) is
//!    geom_core's exact `orient2d` / `incircle`; `Predicate::Uncertain` refuses [`Refusal::Undecidable`]. Every
//!    boundary node lies ON its curve (arcs are split at their angular midpoints, never on the chord).
//! 2. [`mesh_sweep`]: the triangulation swept by extrude (translation) or revolve (rotation, a full 360 with the seam
//!    closed, a profile touching the axis collapsed onto ONE axis node) into prisms, each split into tetrahedra by
//!    THE DIAGONAL RULE: the lateral quad between 2D nodes p, q and layers k, k+1 is cut from (min(p, q), k) to
//!    (max(p, q), k+1), so two prisms sharing a quad always agree; with a triangle's 2D nodes sorted i < j < l the
//!    prism is {i_k j_k l_k l_k+1}, {i_k j_k j_k+1 l_k+1}, {i_k i_k+1 j_k+1 l_k+1}.
//! 3. Quadratic elements: 10-node tetrahedra whose mid-edge nodes are the sweep map at the edge's parametric midpoint,
//!    so a mid node on a profile arc lies on the true cylinder / torus / sphere and a revolve's circumferential mid
//!    node on its true circle; each element's Jacobian determinant is positive at every point of [`rule`]'s list and
//!    at its corners, else [`Refusal::ElementInverted`] names it.
//! 4. Every boundary triangle carries the brep face [`Name`] (and [`Id`]) it lies on, found by REPLAYING the same
//!    extrude / revolve through brep_core and checking all six nodes onto that face's surface (`Surface::distance`).
//! 5. [`Stats`]: node and element counts, smallest 2D angle, smallest and largest dihedral angle, volume.
//! 7. VUGVOLGENERAL (LEDGER SR1341), [`mesh_general`]: ANY validated body whose faces are planes and cylinder
//!    uv-rectangles (after cuts, joins and fillets), by conforming Delaunay on a fixed exact surface (general.rs's doc):
//!    every brep vertex a mesh node and every brep edge a chain of mesh edges, the same [`VolMesh`] shape, every boundary
//!    triangle named by the brep face it came from; [`mesh_body`] takes the swept road when the body is the caller's one
//!    sweep (bit for bit) and this road otherwise. Cone, sphere and torus faces, ellipse and NURBS edges, edges whose
//!    faces meet under [`MIN_EDGE_DIHEDRAL_DEG`] and face corners under [`MIN_CORNER_DEG`] refuse by name.
//! 6. VUGVOLGRADED (LEDGER SR1336), [`mesh_sweep_sized`] / [`mesh_body_sized`]: a [`SizeField`] beside
//!    [`MeshParams`] (whose `h` is then the far field): a curvature rule (`per_quarter_turn`), per-face sizes by brep
//!    Name and a gradation (`grade`). Boundary first: each profile segment is divided at equal increments of its
//!    size-field length; then the SAME Ruppert refinement reads the field at each triangle's centroid (smallest angle
//!    still [`MIN_ANGLE_DEG`]); the sweep keeps one layer partition for every column, as many layers as the far
//!    field, the curvature rule and [`ASPECT_LAYER`] ask; every graded element must keep the dihedral band
//!    [`MIN_DIHEDRAL_DEG`]..[`MAX_DIHEDRAL_DEG`] or [`Refusal::Aspect`] names it. [`mesh_sweep`] / [`mesh_body`] are
//!    the same road with a field of no source: the uniform mesh, bit for bit (tests/uniform_identity.rs pins it).
//!
//! NODE AND FACE ORDER (the Abaqus C3D10 / VTK_QUADRATIC_TETRA convention, 0-based; fea_core depends on it, pinned by
//! `tests/quadratic.rs`): corners 0, 1, 2, 3 (positive volume: (x1 - x0) . ((x2 - x0) x (x3 - x0)) > 0), then the
//! mid-edge nodes 4 (0,1), 5 (1,2), 6 (2,0), 7 (0,3), 8 (1,3), 9 (2,3). A boundary triangle (Abaqus STRI65 / VTK
//! quadratic triangle order) lists its corners 0, 1, 2 counter-clockwise seen from OUTSIDE the body, then the mids
//! 3 (0,1), 4 (1,2), 5 (2,0). [`VolMesh::nodes`] holds the corner nodes first (`0..corners`), then the mid nodes.
//!
//! Refuse, don't guess: every unsupported input is a [`Refusal`] naming what and where, never a wrong number and
//! never a panic. Coordinates are f64 (BP-vug-1); every comparison that needs an epsilon takes the caller's `Tol`
//! (BP-vug-2: [`MIN_ANGLE_DEG`], [`MAX_ARC_STEP`] and [`MIN_CORNER_DEG`] are modelling bounds, not tolerances); the crate
//! is pure, deterministic (Vec and BTreeMap only, no hash order) and allocates only through `alloc` (BP-vug-4).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod cdt;
// VUGVOLGENERAL (SR1341): the 3D Delaunay tetrahedralization the general road builds on.
mod del3;
mod general;
mod profile;
pub mod quadratic;
pub mod rule;
mod size;
mod stats;
mod surface;
mod sweep;
mod tag;

use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, TAU};
use core::fmt;

pub use brep_core::{Brep, Frame, Id, Name, OpKind};
// VUGVOLGENERAL (SR1341): the crate itself, so a caller building the body it meshes (fea_core's tests) needs no second
// dependency (brep_core re-exports geom_core and sketch_core the same way).
pub use brep_core;
pub use geom_core::{Tol, Vec2, Vec3};
pub use quadratic::{t6_area, t10_check, t10_volume};
pub use sketch_core::{EntityId, Profile};
pub use general::mesh_general_rounds;
pub use stats::Stats;
pub use brep_core::SurfaceKind;

/// The refinement's quality bound: every output triangle's smallest angle is at least this (Ruppert's algorithm
/// terminates for bounds below 20.7 degrees when no input corner is sharper than [`MIN_CORNER_DEG`]).
pub const MIN_ANGLE_DEG: f64 = 20.0;
/// The largest arc of its circle a curved element edge may span (45 degrees): the bound the quadratic-geometry
/// error is stated for (the deficit of one piece is r^2 phi^5 / 960 to leading order).
pub const MAX_ARC_STEP: f64 = FRAC_PI_4;
/// The sharpest input corner the refinement accepts; a sharper one refuses [`Refusal::SharpCorner`].
pub const MIN_CORNER_DEG: f64 = 60.0;

/// VUGVOLGRADED (SR1336): the default gradation of a [`SizeField`]: neighbouring sizes one local size apart differ
/// by at most this ratio (the field is (grade - 1)-Lipschitz). 1.3 is Netgen's default `grading` 0.3 ("moderate";
/// Schöberl, Comput. Visual. Sci. 1 (1997) 41-52) and inside the 1.2-1.5 range the gradation-control literature uses
/// (Borouchaki, Hecht & Frey, IJNME 43 (1998) 1143-1165); both recalled, not checked against the documents. A
/// modelling bound, not a tolerance.
pub const DEFAULT_GRADE: f64 = 1.3;
/// The tallest prism a graded sweep makes, as a multiple of the size at its column (the layer rule): a modelling
/// bound; the element's dihedral band ([`MIN_DIHEDRAL_DEG`], [`MAX_DIHEDRAL_DEG`]) is the judge.
pub const ASPECT_LAYER: f64 = 3.0;
/// The dihedral band every corner tetrahedron of a GRADED mesh must keep, else [`Refusal::Aspect`]: SR1329's own
/// pinned band over every uniform fixture (tests/sweep.rs, measured floor 6.01 degrees). Modelling bounds.
pub const MIN_DIHEDRAL_DEG: f64 = 5.0;
pub const MAX_DIHEDRAL_DEG: f64 = 175.0;
/// NOT a geometric tolerance: a relative guard on a boundary segment's piece COUNT. The count is ceil of the
/// segment's size-field length I (an integral of ds / h computed by quadrature); when I is an integer N up to
/// rounding (a quarter circle at per_quarter_turn 3, a line of length 10 at h 10 / 7) the guard makes the count N.
/// Without it the count can come out N + 1: still conforming (each piece shorter than asked), one piece more.
pub const COUNT_ROUNDING: f64 = 1e-9;
/// The graded estimate's factor on the size field's equilateral-triangle count (Ruppert's triangles are smaller
/// than the equilateral of edge h), measured to bound the real count on every graded fixture (tests/graded.rs prints
/// the ratio): a refusal by estimate comes before anything per element is allocated.
pub const ESTIMATE_SLACK: f64 = 2.0;
/// VUGVOLGENERAL (SR1341), modelling bounds of the general road. The smallest angle between the two face half-planes
/// at a brep edge: below it the protecting balls of one face hold the other face's nodes at every scale (the restart
/// rounds would not converge), so the body refuses `SharpEdge` (owed VOLMESH-SHARP).
pub const MIN_EDGE_DIHEDRAL_DEG: f64 = 90.0;
/// The restart rounds [`mesh_general`] allows before `NotConforming`.
pub const MAX_ROUNDS: u32 = 32;
/// The chain reconciliations per round before `NotConforming`.
pub const MAX_RECONCILE: u32 = 16;
/// The quality pass refines an inside tetrahedron whose circumradius exceeds this many times its shortest edge
/// (Shewchuk's radius-edge bound for Delaunay refinement, recalled) ...
pub const RADIUS_EDGE: f64 = 2.0;
/// ... or whose smallest dihedral angle is under this (degrees).
pub const QUALITY_DIHEDRAL_DEG: f64 = 10.0;
/// After the quality pass a general mesh whose smallest dihedral angle is under this refuses `Aspect` (SR1336's graded
/// floor): a sliver is never returned silently.
pub const MIN_GENERAL_DIHEDRAL_DEG: f64 = 5.0;

/// One face's target size (mm), the face named by the replayed brep `Name` it carries: a side face sizes its profile
/// segment's edges; a cap face (the profile triangulation itself) lowers the far field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceSize {
    pub name: Name,
    pub h: f64,
}

/// VUGVOLGRADED (SR1336): a size field beside [`MeshParams`], whose `h` is then the FAR-FIELD size.
/// `per_quarter_turn: Some(n)`: every profile arc of radius r gets edges no longer than r (pi / 2) / n (and a
/// revolve's sweep circle at most a quarter turn / n per layer); `faces`: per-face target sizes by brep Name;
/// `grade`: the gradation (> 1). A field with no source ([`SizeField::is_uniform`]) is the uniform mesh, bit for bit.
#[derive(Clone, Debug, PartialEq)]
pub struct SizeField {
    pub per_quarter_turn: Option<u32>,
    pub faces: Vec<FaceSize>,
    pub grade: f64,
}

impl SizeField {
    /// No source, the default grade: the uniform mesh.
    pub fn new() -> Self {
        SizeField { per_quarter_turn: None, faces: Vec::new(), grade: DEFAULT_GRADE }
    }
    /// Whether the field has no source (then every size is h).
    pub fn is_uniform(&self) -> bool {
        self.per_quarter_turn.is_none() && self.faces.is_empty()
    }
}

impl Default for SizeField {
    fn default() -> Self {
        Self::new()
    }
}

/// What the caller asks of a mesh: the target edge length `h` (mm) and the largest element count it will accept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshParams {
    pub h: f64,
    pub max_elements: u64,
}

/// The sweep that made the body: the same arguments brep_core's `extrude` / `revolve` take.
#[derive(Clone, Copy, Debug)]
pub enum Sweep<'a> {
    Extrude { profile: &'a Profile, frame: Frame, dir: Vec3, length: f64 },
    Revolve { profile: &'a Profile, frame: Frame, axis_o: Vec2, axis_d: Vec2, angle: f64 },
}

impl<'a> Sweep<'a> {
    /// The profile swept.
    pub fn profile(&self) -> &'a Profile {
        match self {
            Sweep::Extrude { profile, .. } | Sweep::Revolve { profile, .. } => profile,
        }
    }
    /// The operation brep_core records for this sweep.
    pub fn op(&self) -> OpKind {
        match self {
            Sweep::Extrude { .. } => OpKind::Extrude,
            Sweep::Revolve { .. } => OpKind::Revolve,
        }
    }
    /// THE sweep map: the sketch point `q` carried a fraction `s` (0 = the start cap, 1 = the end) along the sweep,
    /// in brep_core's own frame convention (extrude: `frame.at(q) + dir_unit * length * s`; revolve: the meridian frame
    /// of brep_core's revolve). Refuses a degenerate direction or axis by name.
    pub fn point(&self, q: Vec2, s: f64, tol: Tol) -> Result<Vec3, Refusal> {
        Ok(sweep::Map::new(self, tol)?.at(q, s))
    }
}

/// A curved entity a refusal names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entity {
    /// A profile segment: its loop (0 the outer, then the holes in order), its index in the loop, its sketch entity.
    Segment { loop_: u32, segment: u32, src: EntityId },
    /// The circle the revolve's farthest profile point sweeps.
    Sweep,
    /// VUGVOLGENERAL (SR1341): a brep edge of the body (the general road).
    Edge { id: Id },
}

/// Every way volmesh_core says no.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    /// A parameter outside its domain (named): h, the budget, the length, the angle, a direction.
    BadParam(&'static str),
    /// A loop of the profile has no edge.
    EmptyProfile,
    /// The segment's end is not the next segment's start within `Tol.lin`; `gap` is the distance.
    OpenLoop { loop_: u32, segment: u32, gap: f64 },
    /// A line no longer than `Tol.lin`, or an arc of radius <= `Tol.lin` or sweep <= `Tol.ang` (or past a full turn).
    DegenerateSegment { loop_: u32, segment: u32 },
    /// The outer loop is not counter-clockwise, or a hole not clockwise (exact signed area).
    Orientation { loop_: u32 },
    /// Two curves of the profile cross or touch somewhere other than the shared end of consecutive segments.
    SelfIntersection { a: (u32, u32), b: (u32, u32) },
    /// A hole that is not inside the outer loop, or that lies inside another hole.
    HoleOutside { hole: u32 },
    /// An input corner (at the start of `vertex`, the segment index) sharper than [`MIN_CORNER_DEG`]: Ruppert's
    /// refinement does not terminate there. What a person can do: round that corner with a sketch fillet of any
    /// radius (a tangent arc makes the corner 180 degrees). The general fix, concentric-shell splitting, is owed as
    /// VOLMESH-SHARP.
    SharpCorner { loop_: u32, vertex: u32, degrees: f64 },
    /// At `h` a curved entity would get element edges spanning more than [`MAX_ARC_STEP`] of their circle (a hole
    /// too small for h, or the revolve's largest circle); `max_h` is an h that passes: r phi over the fewest pieces
    /// of at most 45 degrees.
    MeshTooCoarse { entity: Entity, h: f64, max_h: f64 },
    /// At this h the straight pieces of two curves cross (two features closer than an arc's sagitta), or an arc
    /// midpoint lands past another boundary. What a person can do: mesh with a smaller h (the sagitta shrinks as
    /// h squared). Conformity to curves that nearly touch at any h is owed to the general mesher, VOLMESH-GENERAL.
    Crowded { a: (u32, u32), b: (u32, u32) },
    /// The mesh would hold more than `budget` elements: checked from the estimate 3 x layers x (ceil(area / (sqrt(3)
    /// / 4 h^2)) + boundary nodes) BEFORE anything is allocated, and again as the refinement grows (`elements` is
    /// then the count reached; the arena never grows past the budget's share).
    TooLarge { elements: u64, budget: u64 },
    /// An exact predicate returned `Uncertain` (a non-finite or out-of-range coordinate), or the triangulation met
    /// a configuration it cannot decide; nothing is guessed.
    Undecidable,
    /// This element's Jacobian determinant is not positive at one of the listed points (or its corners are flat).
    ElementInverted { element: u32 },
    /// [`mesh_body`]: the body holds an entity (a face, else an edge, else a vertex, first in arena order) that this
    /// sweep did not make (a fillet, chamfer, boolean or import entity), or a face (name and surface) the replay does
    /// not have (`id` is then that face of the body; a face only the replay has is named by the replay's Id).
    NotSwept { id: Id, op: OpKind },
    /// This boundary triangle's name resolves to no single face of the replayed brep, or one of its nodes lies off
    /// that face's surface by more than `Tol.lin`.
    Untagged { triangle: u32 },
    /// brep_core's own refusal for the replayed sweep (ObliqueArc, ProfileCrossesAxis, "arc touching the axis
    /// inside its sweep", ...).
    Brep(brep_core::Refusal),
    /// VUGVOLGRADED (SR1336): a [`FaceSize`] names a face the replayed body does not carry (or one that is neither a
    /// side nor a cap face of the sweep).
    NoSuchFace { name: Name },
    /// A size the field asks for (the far field, a face size, or a curvature size r (pi / 2) / n) is at or below
    /// `Tol.lin`: no edge can be that short and still be told apart from a point.
    SizeBelowTol { size: f64 },
    /// A graded mesh's corner tetrahedron has a dihedral angle outside [`MIN_DIHEDRAL_DEG`, `MAX_DIHEDRAL_DEG`]: the
    /// worst angle, the element and its centroid. What a person can do: a finer far field (smaller h) when the
    /// elements are flat (a thin layer under a coarse field), more layers (a smaller size on the sweep) when they are
    /// needles.
    Aspect { element: u32, degrees: f64, centroid: Vec3 },
    /// VUGVOLGENERAL (SR1341): the body has no solid.
    EmptyBody,
    /// The body is more than one solid (a study is one connected body, fea_core's `Disconnected`; mesh each solid).
    MultipleSolids { solids: u32 },
    /// A face the general road does not mesh: a cone, sphere or torus (owed VOLMESH-GENERAL-QUADRIC), or a curved face
    /// with no uv rectangle.
    UnsupportedSurface { face: Id, kind: SurfaceKind },
    /// An edge that is neither a line nor a circle (an ellipse or a NURBS curve).
    UnsupportedCurve { edge: Id },
    /// The two faces at this edge meet at `degrees` between their half-planes, under [`MIN_EDGE_DIHEDRAL_DEG`].
    SharpEdge { edge: Id, degrees: f64 },
    /// This face's corner at `vertex` is `degrees`, under [`MIN_CORNER_DEG`].
    SharpFaceCorner { face: Id, vertex: Id, degrees: f64 },
    /// The general road did not conform within `rounds` (restart rounds, or chain reconciliations); `at` is the last
    /// place it failed.
    NotConforming { rounds: u32, at: Vec3 },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::BadParam(what) => write!(f, "BadParam: {what} is outside its domain"),
            Refusal::EmptyProfile => write!(f, "EmptyProfile: a loop of the profile has no edge"),
            Refusal::OpenLoop { loop_, segment, gap } => {
                write!(f, "OpenLoop: loop {loop_} segment {segment} ends {gap:e} mm from the next segment's start")
            }
            Refusal::DegenerateSegment { loop_, segment } => write!(f, "DegenerateSegment: loop {loop_} segment {segment}"),
            Refusal::Orientation { loop_ } => write!(f, "Orientation: loop {loop_} runs the wrong way"),
            Refusal::SelfIntersection { a, b } => {
                write!(f, "SelfIntersection: segment {:?} meets segment {:?} away from their shared end", a, b)
            }
            Refusal::HoleOutside { hole } => write!(f, "HoleOutside: hole {hole} is not inside the outer loop alone"),
            Refusal::SharpCorner { loop_, vertex, degrees } => write!(
                f,
                "SharpCorner: loop {loop_} vertex {vertex} is {degrees:.2} degrees, sharper than {MIN_CORNER_DEG}; round it with a sketch fillet"
            ),
            Refusal::MeshTooCoarse { entity, h, max_h } => {
                write!(f, "MeshTooCoarse: {:?} at h {h} spans more than 45 degrees per element edge; h {max_h:.6} passes", entity)
            }
            Refusal::Crowded { a, b } => write!(f, "Crowded: segments {:?} and {:?} are closer than an arc's sagitta at this h; mesh finer", a, b),
            Refusal::TooLarge { elements, budget } => write!(f, "TooLarge: the mesh needs {elements} elements, the budget is {budget}"),
            Refusal::Undecidable => write!(f, "Undecidable: an exact predicate could not decide a configuration"),
            Refusal::ElementInverted { element } => write!(f, "ElementInverted: element {element} has det J <= 0"),
            Refusal::NotSwept { id, op } => write!(f, "NotSwept: entity {:?} was made by {:?}, not by this sweep", id, op),
            Refusal::Untagged { triangle } => write!(f, "Untagged: boundary triangle {triangle} resolves to no single face"),
            Refusal::Brep(r) => write!(f, "Brep: {:?}", r),
            Refusal::NoSuchFace { name } => write!(
                f,
                "NoSuchFace: the body carries no side or cap face named [{:?} {:?} {} {}]",
                name.op, name.role, name.a, name.b
            ),
            Refusal::SizeBelowTol { size } => write!(f, "SizeBelowTol: a size of {size:e} mm is at or below the linear tolerance"),
            Refusal::Aspect { element, degrees, centroid } => write!(
                f,
                "Aspect: element {element} at ({:.3}, {:.3}, {:.3}) has a {degrees:.2} degree dihedral angle, outside [{MIN_DIHEDRAL_DEG}, {MAX_DIHEDRAL_DEG}]; use a finer far field (a smaller h) where a thin layer lies under coarse elements, or more layers (a smaller size at that column) where the elements are taller than wide",
                centroid.x, centroid.y, centroid.z
            ),
            Refusal::EmptyBody => write!(f, "EmptyBody: the body holds no solid"),
            Refusal::MultipleSolids { solids } => {
                write!(f, "MultipleSolids: the body is {solids} separate solids; a mesh for analysis is one solid")
            }
            Refusal::UnsupportedSurface { face, kind } => {
                write!(f, "UnsupportedSurface: face {:?} is a {:?}; the general mesher takes planes and cylinders", face, kind)
            }
            Refusal::UnsupportedCurve { edge } => {
                write!(f, "UnsupportedCurve: edge {:?} is neither a line nor a circle", edge)
            }
            Refusal::SharpEdge { edge, degrees } => write!(
                f,
                "SharpEdge: the faces at edge {:?} meet at {degrees:.2} degrees, under {MIN_EDGE_DIHEDRAL_DEG}",
                edge
            ),
            Refusal::SharpFaceCorner { face, vertex, degrees } => write!(
                f,
                "SharpFaceCorner: face {:?} has a {degrees:.2} degree corner at vertex {:?}, under {MIN_CORNER_DEG}",
                face, vertex
            ),
            Refusal::NotConforming { rounds, at } => write!(
                f,
                "NotConforming: the mesh did not conform to the body within {rounds} rounds; last at ({:.3}, {:.3}, {:.3})",
                at.x, at.y, at.z
            ),
        }
    }
}

impl From<brep_core::Refusal> for Refusal {
    fn from(r: brep_core::Refusal) -> Self {
        Refusal::Brep(r)
    }
}

/// One boundary edge of the 2D mesh: nodes `a` -> `b` (material on the left), the profile segment it lies on, the
/// curve parameter range (lines 0..1, arcs in radians) and the curve's own midpoint between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundaryEdge2 {
    pub a: u32,
    pub b: u32,
    pub loop_: u32,
    pub segment: u32,
    pub src: EntityId,
    pub t0: f64,
    pub t1: f64,
    pub mid: Vec2,
}

/// The 2D quality triangulation of a profile: triangles counter-clockwise, every boundary edge with its curve.
#[derive(Clone, Debug, PartialEq)]
pub struct Tri2 {
    pub nodes: Vec<Vec2>,
    pub tris: Vec<[u32; 3]>,
    pub boundary: Vec<BoundaryEdge2>,
    /// The smallest angle of any triangle, in degrees.
    pub min_angle_deg: f64,
}

/// One boundary triangle (six nodes, the order in the crate doc), the element it belongs to, and the replayed brep
/// face it lies on (`name` is that face's own Name, `face` its Id); `src` is the profile segment's sketch entity for
/// a side face (none on a cap).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundaryTri {
    pub nodes: [u32; 6],
    pub element: u32,
    pub name: Name,
    pub face: Id,
    pub src: Option<EntityId>,
}

/// The volume mesh: positions (corner nodes first), 10-node tetrahedra (the order in the crate doc), boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct VolMesh {
    pub nodes: Vec<Vec3>,
    pub corners: u32,
    pub tets: Vec<[u32; 10]>,
    pub boundary: Vec<BoundaryTri>,
}

impl VolMesh {
    /// The ten positions of element `e`.
    pub fn element(&self, e: usize) -> [Vec3; 10] {
        let t = &self.tets[e];
        core::array::from_fn(|i| self.nodes[t[i] as usize])
    }
}

/// A swept mesh: the volume mesh, the 2D mesh it was swept from, and the replayed body it is tagged against.
#[derive(Clone, Debug)]
pub struct SweptMesh {
    pub mesh: VolMesh,
    pub plane: Tri2,
    pub body: Brep,
    stats: Stats,
    /// The far-field h and, for a graded mesh, the resolved size field.
    h: f64,
    field: Option<size::Field>,
}

impl SweptMesh {
    /// The statistics a caller prints (`Display` gives the one line both faces show).
    pub fn stats(&self) -> Stats {
        self.stats
    }
    /// VUGVOLGRADED (SR1336): the size (mm) the mesh was asked for at the sketch point `q` (h everywhere for a
    /// uniform mesh).
    pub fn size_at(&self, q: Vec2) -> f64 {
        match &self.field {
            Some(f) => f.at(q),
            None => self.h,
        }
    }
}

fn check_h(h: f64) -> Result<(), Refusal> {
    if !(h.is_finite() && h > 0.0) {
        return Err(Refusal::BadParam("h"));
    }
    Ok(())
}

/// The quality 2D triangulation of `profile` at target edge length `h`, refusing past `max_triangles`.
pub fn triangulate(profile: &Profile, h: f64, max_triangles: u64, tol: Tol) -> Result<Tri2, Refusal> {
    check_h(h)?;
    if max_triangles == 0 {
        return Err(Refusal::BadParam("budget"));
    }
    let segs = profile::validate(profile, tol)?;
    let counts = profile::piece_counts(&segs, h, tol)?;
    let est = profile::estimate(&segs, &counts, h, 1);
    if est > max_triangles {
        return Err(Refusal::TooLarge { elements: est, budget: max_triangles });
    }
    let pieces = profile::pieces(&segs, &profile::uniform_params(&segs, &counts), tol)?;
    cdt::refine(&segs, &pieces, cdt::Size::Uniform(h), max_triangles, 1, tol)
}

/// Mesh the body `sweep` makes at one size `h` everywhere: [`mesh_sweep_sized`] with a field of no source
/// ([`SizeField::new`]) — ONE road.
pub fn mesh_sweep(sweep: &Sweep, params: &MeshParams, tol: Tol) -> Result<SweptMesh, Refusal> {
    mesh_sweep_sized(sweep, params, &SizeField::new(), tol)
}

/// VUGVOLGRADED (SR1336): mesh the body `sweep` makes under the size field `field`, `params.h` the far field. Each
/// stage has one implementation; a field with no source takes the uniform arm of each (the SR1329 mesh, bit for bit).
/// In order, the first refusal returns: h and the budget; the grade (finite, > 1) and per_quarter_turn (>= 2);
/// SizeBelowTol (the far field and every face size, graded only); the sweep's parameters; the profile; then
/// UNIFORM: the layers (MeshTooCoarse), the estimate (TooLarge), the replay (brep's refusal); GRADED: the replay,
/// the curvature sizes (SizeBelowTol), the face names (NoSuchFace), the layers, the estimate (TooLarge); then the
/// boundary pieces (Crowded), the refinement (TooLarge), GRADED: the real layer count (TooLarge, elements = 2D
/// triangles x 3 x layers), the sweep, GRADED: every corner tetrahedron's dihedral band (Aspect); the quadratic nodes
/// (ElementInverted) and the names (Untagged).
pub fn mesh_sweep_sized(sweep: &Sweep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<SweptMesh, Refusal> {
    let h = params.h;
    check_h(h)?;
    if params.max_elements == 0 {
        return Err(Refusal::BadParam("budget"));
    }
    if !(field.grade.is_finite() && field.grade > 1.0) {
        return Err(Refusal::BadParam("grade"));
    }
    if matches!(field.per_quarter_turn, Some(n) if n < 2) {
        return Err(Refusal::BadParam("per_quarter_turn"));
    }
    let graded = !field.is_uniform();
    if graded {
        if !(h > tol.lin) {
            return Err(Refusal::SizeBelowTol { size: h });
        }
        for f in &field.faces {
            if f.h.is_nan() || f.h == f64::INFINITY {
                return Err(Refusal::BadParam("face size"));
            }
            if !(f.h > tol.lin) {
                return Err(Refusal::SizeBelowTol { size: f.h });
            }
        }
    }
    match *sweep {
        Sweep::Extrude { length, dir, .. } => {
            if !(length.is_finite() && length > tol.lin) {
                return Err(Refusal::BadParam("extrude length"));
            }
            if !dir.is_finite() {
                return Err(Refusal::BadParam("extrude direction"));
            }
        }
        Sweep::Revolve { angle, .. } => {
            if !(angle.is_finite() && angle > tol.ang && angle <= TAU + tol.ang) {
                return Err(Refusal::BadParam("revolve angle"));
            }
        }
    }
    let segs = profile::validate(sweep.profile(), tol)?;
    let map = sweep::Map::new(sweep, tol)?;
    let max = params.max_elements;
    // Layers, boundary node parameters, the estimate and the replay: the uniform arm or the graded one.
    let (resolved, layers, params_2d, body) = if !graded {
        let layers = map.layers(&segs, h, tol)?;
        let counts = profile::piece_counts(&segs, h, tol)?;
        let est = profile::estimate(&segs, &counts, h, 3 * layers as u64);
        if est > max {
            return Err(Refusal::TooLarge { elements: est, budget: max });
        }
        let body = replay(sweep, tol)?;
        (None, layers, profile::uniform_params(&segs, &counts), body)
    } else {
        let body = replay(sweep, tol)?;
        let f = size::resolve(&segs, &map, &body, field, h, tol)?;
        let outline: Vec<Vec2> = segs.iter().flat_map(|l| profile::sampled(l)).collect();
        let layers = map.layers_sized(&segs, &f, &outline, tol)?;
        let counts = f.counts(&segs, tol);
        let boundary: u64 = counts.iter().flatten().fold(0u64, |a, &k| a.saturating_add(k));
        let est = f.triangles(&segs, boundary).saturating_mul(3u64.saturating_mul(layers));
        if est > max {
            return Err(Refusal::TooLarge { elements: est, budget: max });
        }
        let ps = f.params(&segs, &counts);
        (Some(f), layers, ps, body)
    };
    let body_volume = brep_core::properties(&body, tol)?.volume;
    let pieces = profile::pieces(&segs, &params_2d, tol)?;
    let size = match &resolved {
        None => cdt::Size::Uniform(h),
        Some(f) => cdt::Size::Field(f),
    };
    let plane = cdt::refine(&segs, &pieces, size, max, 3 * layers as u64, tol)?;
    let layers = match &resolved {
        None => layers,
        Some(f) => {
            let real = map.layers_sized(&segs, f, &plane.nodes, tol)?.max(layers);
            let need = (plane.tris.len() as u64).saturating_mul(3).saturating_mul(real);
            if need > max {
                return Err(Refusal::TooLarge { elements: need, budget: max });
            }
            real
        }
    };
    let built = sweep::build(&plane, &map, layers, tol)?;
    if resolved.is_some() {
        aspect(&built)?;
    }
    let (nodes, tets, vols) = quadratic::complete(&plane, &map, &built)?;
    let boundary = tag::boundary(&plane, &map, &built, &nodes, &tets, &segs, &body, tol)?;
    let corners = built.nodes.len() as u32;
    let mesh = VolMesh { nodes, corners, tets, boundary };
    let stats = stats::measure(&mesh, &plane, &vols, body_volume);
    Ok(SweptMesh { mesh, plane, body, stats, h, field: resolved })
}

/// The graded mesh's element judge: every corner tetrahedron's six dihedral angles (stats.rs `dihedrals`) inside
/// [MIN_DIHEDRAL_DEG, MAX_DIHEDRAL_DEG], else Aspect naming the first element outside, its worst angle and centroid.
fn aspect(built: &sweep::Built) -> Result<(), Refusal> {
    for (e, t) in built.tets.iter().enumerate() {
        let p = [built.nodes[t[0] as usize], built.nodes[t[1] as usize], built.nodes[t[2] as usize], built.nodes[t[3] as usize]];
        let (mut lo, mut hi) = (f64::INFINITY, 0.0f64);
        for d in stats::dihedrals(p) {
            lo = lo.min(d.to_degrees());
            hi = hi.max(d.to_degrees());
        }
        if lo < MIN_DIHEDRAL_DEG || hi > MAX_DIHEDRAL_DEG {
            let degrees = if lo < MIN_DIHEDRAL_DEG { lo } else { hi };
            let centroid = (p[0] + p[1] + p[2] + p[3]) / 4.0;
            return Err(Refusal::Aspect { element: e as u32, degrees, centroid });
        }
    }
    Ok(())
}

/// Mesh `body` at one size: [`mesh_body_sized`] with [`SizeField::new`] — ONE road.
pub fn mesh_body(body: &Brep, sweep: &Sweep, params: &MeshParams, tol: Tol) -> Result<BodyMesh, Refusal> {
    mesh_body_sized(body, sweep, params, &SizeField::new(), tol)
}

/// Mesh `body`, whose last sweep was `sweep`: when every face, edge and vertex carries the sweep's operation and the
/// body's faces (name and surface) are the replay's, the SWEPT road ([`mesh_sweep_sized`], bit for bit as before);
/// otherwise (a filleted, cut or joined body; `NotSwept` names why) the GENERAL road ([`mesh_general`]).
pub fn mesh_body_sized(body: &Brep, sweep: &Sweep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<BodyMesh, Refusal> {
    let op = sweep.op();
    let swept = tag::check_ops(body, op).is_ok() && tag::check_names(body, &replay(sweep, tol)?, op).is_ok();
    if swept {
        Ok(BodyMesh::Swept(mesh_sweep_sized(sweep, params, field, tol)?))
    } else {
        Ok(BodyMesh::General(mesh_general(body, params, field, tol)?))
    }
}

/// VUGVOLGENERAL (SR1341): mesh ANY validated body whose faces are planes and cylinder uv-rectangles, `params.h` the
/// far field of `field` (general.rs's doc: conforming Delaunay on a fixed exact surface; every refusal named).
pub fn mesh_general(body: &Brep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<GeneralMesh, Refusal> {
    general::mesh_general_rounds(body, params, field, MAX_ROUNDS, tol)
}

/// VUGVOLGENERAL (SR1341): the a-priori element estimate the general road refuses `TooLarge` by, before meshing.
pub fn general_estimate(body: &Brep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<u64, Refusal> {
    general::estimate_of(body, params, field, tol)
}

/// A mesh of a body by either road.
#[derive(Clone, Debug)]
pub enum BodyMesh {
    Swept(SweptMesh),
    General(GeneralMesh),
}

impl BodyMesh {
    /// The volume mesh fea_core's `Study` takes.
    pub fn mesh(&self) -> &VolMesh {
        match self {
            BodyMesh::Swept(m) => &m.mesh,
            BodyMesh::General(m) => &m.mesh,
        }
    }
}

impl fmt::Display for BodyMesh {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BodyMesh::Swept(m) => write!(f, "swept {}", m.stats()),
            BodyMesh::General(m) => write!(f, "general {}", m.stats),
        }
    }
}

/// A general-road mesh and its statistics.
#[derive(Clone, Debug)]
pub struct GeneralMesh {
    pub mesh: VolMesh,
    pub stats: GeneralStats,
    /// Each restarted round: the check that failed ("protection vertex", "protection wall", "tiling", "inverted"), the
    /// size sources it added and the smallest size among them.
    pub log: Vec<(&'static str, u32, f64)>,
}

/// What a general mesh is: counts, quality, volumes, and what the road did (rounds, reconciliations, interior points,
/// quality insertions, the inside tetrahedra the quality pass found bad before and left bad after).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeneralStats {
    pub nodes: u32,
    pub corners: u32,
    pub elements: u32,
    pub boundary: u32,
    /// The smallest angle of any face triangle (degrees).
    pub min_angle_2d_deg: f64,
    pub min_dihedral_deg: f64,
    pub max_dihedral_deg: f64,
    /// The curved T10 volume, the corner tetrahedra's, and brep_core's.
    pub volume: f64,
    pub volume_linear: f64,
    pub body_volume: f64,
    pub rounds: u32,
    pub reconcile: u32,
    pub surface_nodes: u32,
    pub interior_points: u32,
    pub quality_inserted: u32,
    /// Interior vertices the sliver step moved.
    pub relocated: u32,
    /// Chord slivers the sliver step peeled off a cylinder face.
    pub peeled: u32,
    /// Interior vertex moves that untangled a curved element its surface mid nodes inverted.
    pub untangled: u32,
    pub bad_before: u32,
    pub bad_after: u32,
    pub estimate: u64,
}

impl fmt::Display for GeneralStats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "mesh: {} nodes ({} corners), {} T10, dihedral {:.2} .. {:.2} deg, min face angle {:.2} deg, volume {:.6} mm3 (body {:.6}); {} round(s), {} quality insertions, {} relocations, {} peeled, {} untangling moves, {} bad left",
            self.nodes, self.corners, self.elements, self.min_dihedral_deg, self.max_dihedral_deg, self.min_angle_2d_deg,
            self.volume, self.body_volume, self.rounds, self.quality_inserted, self.relocated, self.peeled, self.untangled, self.bad_after
        )
    }
}

/// brep_core's body for the sweep, with the same arguments.
fn replay(sweep: &Sweep, tol: Tol) -> Result<Brep, Refusal> {
    Ok(match *sweep {
        Sweep::Extrude { profile, frame, dir, length } => brep_core::extrude(profile, &frame, dir, length, tol)?,
        Sweep::Revolve { profile, frame, axis_o, axis_d, angle } => {
            brep_core::revolve(profile, &frame, axis_o, axis_d, angle, tol)?
        }
    })
}
