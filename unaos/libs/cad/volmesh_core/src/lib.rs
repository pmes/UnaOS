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
//!    sweep (bit for bit) and this road otherwise. MESH-QUADRIC (LEDGER SR1522): cone and ring-torus faces too (a chamfer,
//!    a fillet of a round edge, a revolved shoulder), clear of the axis within [`MAX_PATCH_RHO_RATIO`]. VOLMESH-SPHERE
//!    (LEDGER SR1566): sphere faces reaching at most one pole (a ball end, a dome, a band). A whole ball,
//!    ellipse and NURBS edges, edges whose faces meet under [`MIN_EDGE_DIHEDRAL_DEG`] and face corners under
//!    [`MIN_GENERAL_CORNER_DEG`] refuse by name.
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

pub mod bonded; // VOLMESH-BONDED (SR1585)
mod cdt;
// VUGVOLGENERAL (SR1341): the 3D Delaunay tetrahedralization the general road builds on.
mod del3;
mod general;
mod mirror; // CROSS-SHARP (SR1713)
mod profile;
pub mod quadratic;
pub mod rule;
mod size;
mod stats;
mod surface;
mod sweep;
mod tag;

use alloc::string::String;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, TAU};
use core::fmt;

pub use brep_core::{Brep, Frame, Id, Name, OpKind};
// VUGSTUDYNAMES (SR1364): THE durable face name and its refusal, brep_core's own (no volmesh copy).
pub use brep_core::{NameRefusal, Ref, RefKind};
// VUGVOLGENERAL (SR1341): the crate itself, so a caller building the body it meshes (fea_core's tests) needs no second
// dependency (brep_core re-exports geom_core and sketch_core the same way).
pub use brep_core;
pub use geom_core::{Tol, Vec2, Vec3};
pub use quadratic::{t6_area, t10_check, t10_scaled_jacobian, t10_volume};
pub use sketch_core::{EntityId, Profile};
pub use bonded::{BodyPart, BondRefusal, BondedMesh, bonded_forecast, bonded_touching, mesh_bonded, mesh_bonded_watched}; // VOLMESH-BONDED (SR1585)
pub use general::mesh_general_rounds;
pub use general::{GeneralOptions, MeshProgress, Octree, mesh_general_watched}; // FEAROUNDHOLE (SR1408)
pub use stats::Stats;
pub use brep_core::SurfaceKind;

/// The refinement's quality bound: every output triangle's smallest angle is at least this (Ruppert's algorithm
/// terminates for bounds below 20.7 degrees when no input corner is sharper than [`MIN_CORNER_DEG`]).
pub const MIN_ANGLE_DEG: f64 = 20.0;
/// The largest arc of its circle a curved element edge may span (45 degrees): the bound the quadratic-geometry
/// error is stated for (the deficit of one piece is r^2 phi^5 / 960 to leading order).
pub const MAX_ARC_STEP: f64 = FRAC_PI_4;
/// MESH-QUADRIC (LEDGER SR1522): the general road meshes a cone or torus patch in (sigma rho u, s(v)) with one
/// rho, so a triangle there is stretched in u by the patch's largest distance from the axis over its smallest; past this
/// ratio (or with a pole or an apex in the patch) the face is refused `UnsupportedSurface` by name. A seat's choice:
/// every fillet and chamfer of a hole, boss or shaft step at least twice its own size from the axis is under it.
pub const MAX_PATCH_RHO_RATIO: f64 = 2.0;
/// VOLMESH-SPHERE (LEDGER SR1566): how far from the pole it reaches a sphere patch may run (degrees along the surface; the
/// stereographic picture it is meshed in is flat there and infinite at the far pole). MEASURED: caps from 65 to 150 degrees
/// and balls r 10 on rods down to r 0.5 (177.1) mesh, 37 of 38 at least 10 degrees dihedral; not tried past that.
pub const MAX_CAP_DEG: f64 = 177.0;
/// The surfaces the general road takes, in words, for a refusal naming one of `kind` it does not ([`Refusal`] and doc_core
/// say the same sentence).
pub fn surfaces_taken(kind: SurfaceKind) -> String {
    let mut said = alloc::format!("the general mesher takes planes, cylinders, cone and torus patches clear of the axis whose distance from it changes by at most {MAX_PATCH_RHO_RATIO}x across them, a cone that comes to its point (a drill's), and sphere patches that reach at most one of their two poles");
    if kind == SurfaceKind::Sphere {
        said += "; cut a whole ball in two with a plane and study one half";
    }
    said
}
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
/// at a brep edge the general road takes; a sharper edge refuses `SharpEdge` naming both angles. VOLMESH-SHARP-KEYWAY
/// (LEDGER SR1570): 90 -> 60, MEASURED (release, h 5 grade 1.6): a prism's sweep edge at 80, 70, 60 degrees meshes in
/// one round inside the 9-degree band (least 10.00, 10.16, 10.71); at 55 it never settles (32 rounds) and at 45 its
/// edge's chain grows past 500 nodes in round 1: a keyway's 80.41-degree wall edge is taken. SHARP-40 (LEDGER SR1715): 60 -> 40, both
/// faces starting from one mirrored row (mirror.rs) under [`MIRROR_BELOW_DEG`]. MEASURED (tests/mirror.rs, release): prisms, sloped ends,
/// pointed cones, countersinks over an edge and cross holes from 60 down to 40 degrees all settle, inside the 9-degree band, a round face's seam that ends
/// on such an edge answered in the other face too; at 36.9 (a hole 0.8 of its shaft) one mesh took 27 rounds.
pub const MIN_EDGE_DIHEDRAL_DEG: f64 = 40.0;
/// CROSS-SHARP (LEDGER SR1713): along an edge under this angle both faces are given the same first row of nodes (mirror.rs). MEASURED: plain edges
/// from 60 to 69 degrees (cones, tapered plugs, sloped ends, prisms: 288 meshes), 58 not settled without it and 0 with; crossings of a hole
/// 0.425 to 0.495 of its shaft (64.9 to 60.3 degrees), 13 of 32 and 0.
pub const MIRROR_BELOW_DEG: f64 = 70.0;
/// VOLMESH-SHARP-KEYWAY (LEDGER SR1570): the sharpest face corner the GENERAL road takes (the swept road and cdt.rs keep
/// [`MIN_CORNER_DEG`], Ruppert's 2D input bound). MEASURED (release, grade 1.6, a part-way flat's end wall): 36 .. 60
/// degrees mesh in one or two rounds inside the 9-degree band at h 5 and h 2.5; at 35 an exact predicate cannot decide
/// and at 33.56 (a keyway flat's end wall on an r 12 shaft) the protection check fails at the corner vertex in round 1
/// (owed VOLMESH-SHARP-CORNER). A sharper corner refuses `SharpFaceCorner` naming both angles.
pub const MIN_GENERAL_CORNER_DEG: f64 = 36.0;
/// The restart rounds [`mesh_general`] allows before `NotConforming`.
pub const MAX_ROUNDS: u32 = 32;
/// The chain reconciliations per round before the chains freeze (VOLMESH-LIP, LEDGER SR1565; `NotConforming` before it).
pub const MAX_RECONCILE: u32 = 16;
/// VOLMESH-LIP (LEDGER SR1565): the dihedral angle every element of a mesh whose surface settled by freezing keeps, else
/// [`Refusal::FrozenBand`]: the 9-degree band tests/general.rs pins over every fixture, not a new one.
pub const BAND_DIHEDRAL_DEG: f64 = 9.0;
/// VOLMESH-CURVED-JACOBIAN-FLOOR (LEDGER SR1619): the least scaled Jacobian ([`t10_scaled_jacobian`]) an element should keep:
/// under it the element is FOLDED, its curved side pushed almost through it, and a study says so ([`VolMesh::folded`]).
/// CHOSEN, not derived: an element at 0.0137 raised a mesh's peak stress from 47.27 to 68.50 MPa; two rules were tried for
/// the lift (SR1567), 0.1 (every lift that mattered kept) and no loss at all (three refused).
pub const MIN_SCALED_JACOBIAN: f64 = 0.1;
/// The quality pass refines an inside tetrahedron whose circumradius exceeds this many times its shortest edge
/// (Shewchuk's radius-edge bound for Delaunay refinement, recalled) ...
pub const RADIUS_EDGE: f64 = 2.0;
/// ... or whose smallest dihedral angle is under this (degrees).
pub const QUALITY_DIHEDRAL_DEG: f64 = 10.0;
/// After the quality pass a general mesh whose smallest dihedral angle is under this refuses `Aspect` (SR1336's graded
/// floor): a sliver is never returned silently.
pub const MIN_GENERAL_DIHEDRAL_DEG: f64 = 5.0;

/// One face's target size (mm), the face named by its durable brep_core [`Ref`] (VUGSTUDYNAMES, SR1364: resolved by
/// `Brep::resolve_face` on the body the mesh is tagged against): a side face sizes its profile segment's edges; a cap
/// face (the profile triangulation itself) lowers the far field.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceSize {
    pub face: Ref,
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
#[derive(Clone, Debug, PartialEq)]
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
    /// VOLMESH-THIN-FILLET (SR1555): an element at `at` stays valid only with a mid node moved `off` mm off a curved face
    /// of local radius `radius`, more than [`RELAX_MAX_SHARE`] of it; not taken.
    MidNodeMove { at: Vec3, off: f64, radius: f64 },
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
    /// VUGVOLGRADED (SR1336): a [`FaceSize`] names a face the body does not carry (or one that is neither a side nor a
    /// cap face of the sweep). VUGSTUDYNAMES (SR1364): `face` is the word as given, `why` brep_core's own refusal
    /// (`NoSuch`, `SourceGone`, `WrongKind`).
    NoSuchFace { face: Ref, why: NameRefusal },
    /// VUGSTUDYNAMES (SR1364): a [`FaceSize`]'s face word names `count` faces of the body (a face a boolean split, or
    /// an index word two operands share): none is picked.
    AmbiguousFace { face: Ref, count: u32 },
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
    /// A face the general road does not mesh: a sphere reaching both its poles (VOLMESH-SPHERE, SR1566), a cone or torus patch reaching the axis or past
    /// [`MAX_PATCH_RHO_RATIO`] (MESH-QUADRIC, SR1522, built the rest of VOLMESH-GENERAL-QUADRIC), or a curved face
    /// with no uv rectangle.
    UnsupportedSurface { face: Id, kind: SurfaceKind },
    /// An edge that is not a line, a circle or the crossing of two round faces (an ellipse or a NURBS curve).
    UnsupportedCurve { edge: Id },
    /// The two faces at this edge meet at `degrees` between their half-planes, under [`MIN_EDGE_DIHEDRAL_DEG`].
    SharpEdge { edge: Id, degrees: f64 },
    /// This face's corner at `vertex` is `degrees`, under [`MIN_GENERAL_CORNER_DEG`].
    SharpFaceCorner { face: Id, vertex: Id, degrees: f64 },
    /// The general road did not conform within `rounds` restart rounds. VOLMESH-FORECAST
    /// (LEDGER SR1542): `at` is the place that never settled, the cell (the far field's size) the most rounds restarted
    /// at (SR1520's enclosure named its last tiling restart, not its lip), `check` the check that failed there last and
    /// `times` the rounds it failed in.
    NotConforming { rounds: u32, at: Vec3, check: &'static str, times: u32 },
    /// VOLMESH-FORECAST (LEDGER SR1542): before a round, the forecast found a wall (two faces sharing no edge, `faces`
    /// their durable words) `gap` mm thick at `at` that needs elements of at most `h` mm, and with them the mesh needs
    /// about `elements`, past `budget`. FORECAST-FACE-WORDS (LEDGER SR1564): `ids` the two faces' brep `Id`s, so a caller
    /// that holds the document spells them in its own words (`faces` spells a swept face's sketch entity by its number).
    ThinWall { faces: [String; 2], ids: [Id; 2], gap: f64, at: Vec3, h: f64, elements: u64, budget: u64 },
    /// VOLMESH-LIP (LEDGER SR1565): the surface settled only by withholding `withheld` boundary splits (the chains frozen
    /// at [`MAX_RECONCILE`]) and the element at `at` then has a dihedral angle under [`BAND_DIHEDRAL_DEG`].
    FrozenBand { withheld: u32, degrees: f64, at: Vec3 },
    /// NARROW-GAP (LEDGER SR1678): two bodies' faces (their Ids) that share no whole face come so near at `at` that their triangles cross still
    /// at `size` mm: they touch along a line, or all but.
    GapCloses { faces: [Id; 2], at: Vec3, size: f64 },
    /// NARROW-GAP (LEDGER SR1678): the two bodies of the shared face `face` do not have the same triangles on it, near `at`; no such mesh is given.
    SharedFaceDiffers { face: Id, at: Vec3 },
    /// FEAROUNDHOLE (LEDGER SR1408): the caller's watch ([`mesh_general_watched`]) answered false in round `round`; no
    /// mesh, nothing held.
    Stopped { round: u32 },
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
            Refusal::MidNodeMove { at, off, radius } => write!(
                f,
                "MidNodeMove: the element at ({:.3}, {:.3}, {:.3}) stays valid only with a mid node {off:.4} mm off a face of radius {radius:.3} mm ({:.1} %, past the {:.0} % allowed); use a finer h or more element edges per quarter turn (quarter=) there",
                at.x, at.y, at.z, 100.0 * off / radius, 100.0 * RELAX_MAX_SHARE
            ),
            Refusal::NotSwept { id, op } => write!(f, "NotSwept: entity {:?} was made by {:?}, not by this sweep", id, op),
            Refusal::Untagged { triangle } => write!(f, "Untagged: boundary triangle {triangle} resolves to no single face"),
            Refusal::Brep(r) => write!(f, "Brep: {:?}", r),
            Refusal::NoSuchFace { face, why } => write!(
                f,
                "NoSuchFace: the size field names the face {}, which the body does not carry as a side or cap face ({})",
                face.to_word(),
                why_words(why)
            ),
            Refusal::AmbiguousFace { face, count } => write!(
                f,
                "AmbiguousFace: the size field names the face {}, which is {count} faces of the body; name one of them by its source word",
                face.to_word()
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
                write!(f, "UnsupportedSurface: face {:?} is a {:?}; {}", face, kind, surfaces_taken(*kind))
            }
            Refusal::UnsupportedCurve { edge } => {
                write!(f, "UnsupportedCurve: edge {:?} is a free-form curve, or a crossing that is no whole turn; the mesher takes lines, circles and the edge a cut leaves on a cylinder or a cone", edge)
            }
            Refusal::SharpEdge { edge, degrees } => write!(
                f,
                "SharpEdge: the faces at edge {:?} meet at {degrees:.2} degrees; the general mesher takes edges of at least {MIN_EDGE_DIHEDRAL_DEG} degrees",
                edge
            ),
            Refusal::SharpFaceCorner { face, vertex, degrees } => write!(
                f,
                "SharpFaceCorner: face {:?} has a {degrees:.2} degree corner at vertex {:?}; the general mesher takes face corners of at least {MIN_GENERAL_CORNER_DEG} degrees",
                face, vertex
            ),
            Refusal::NotConforming { rounds, at, check, times } => write!(
                f,
                "NotConforming: the mesh did not conform to the body within {rounds} rounds; it never settled near ({:.3}, {:.3}, {:.3}), where the {check} check failed in {times} of them",
                at.x, at.y, at.z
            ),
            Refusal::ThinWall { faces, gap, at, h, elements, budget, .. } => write!(
                f,
                "ThinWall: the wall between {} and {} is {gap:.3} mm thick at ({:.3}, {:.3}, {:.3}); it needs elements of at most {h:.3} mm there, and the mesh then needs about {elements} elements, past the limit of {budget}: raise the limit, thicken the wall, or study a smaller part",
                faces[0], faces[1], at.x, at.y, at.z
            ),
            Refusal::FrozenBand { withheld, degrees, at } => write!(
                f,
                "FrozenBand: the surface settled only with {withheld} boundary splits withheld, and an element at ({:.3}, {:.3}, {:.3}) then has a {degrees:.2} degree dihedral angle, under the {BAND_DIHEDRAL_DEG} degrees such a mesh must keep; mesh with another h",
                at.x, at.y, at.z
            ),
            Refusal::GapCloses { at, size, .. } => write!(
                f,
                "GapCloses: two bodies come together near ({:.3}, {:.3}, {:.3}) without sharing a whole face there (their meshes cross still at a size of {size:.3} mm); leave a clear gap between them, or make them touch on a whole face",
                at.x, at.y, at.z
            ),
            Refusal::SharedFaceDiffers { at, .. } => write!(
                f,
                "SharedFaceDiffers: the two bodies' meshes do not match on the face they share, near ({:.3}, {:.3}, {:.3}); mesh with another size",
                at.x, at.y, at.z
            ),
            Refusal::Stopped { round } => write!(f, "Stopped: meshing was stopped in round {round}; there is no mesh"),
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

/// One boundary triangle (six nodes, the order in the crate doc), the element it belongs to, and the face it lies on:
/// `face` is the Id of that face OF [`VolMesh::body`] on every road; `src` is the profile segment's sketch entity for a
/// side face (none on a cap). VUGSTUDYNAMES (SR1364): the triangle carries no generator `Name`, so nothing selects a
/// face by the old index name; a face is selected by its durable [`Ref`] through [`VolMesh::face`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundaryTri {
    pub nodes: [u32; 6],
    pub element: u32,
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
    /// VUGSTUDYNAMES (SR1364): the body the boundary is tagged against (the caller's body on [`mesh_body`] and
    /// [`mesh_general`], the sweep's replay on [`mesh_sweep`]): every `BoundaryTri::face` is one of its face Ids, and
    /// its faces' sources are the durable names [`VolMesh::face`] resolves.
    pub body: Brep,
    /// VOLMESH-THIN-FILLET (SR1555): the mid nodes the general road moved off their curved face toward their chord to
    /// keep an element valid (empty on every other mesh): geometry the solver does not have on the true surface.
    pub moved: Vec<OffSurface>,
}

/// VOLMESH-THIN-FILLET (SR1555): a mid node moved off its curved face: its node, how far it now is from where it sat on
/// the surface (mm), and the local radius of curvature there (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OffSurface {
    pub node: u32,
    pub off: f64,
    pub radius: f64,
}

/// VOLMESH-CURVED-JACOBIAN-FLOOR (LEDGER SR1619): what [`VolMesh::folded`] says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Folded {
    pub count: u32,
    pub least: f64,
    pub at: Vec3,
}

/// VOLMESH-THIN-FILLET (SR1555): the largest move of a mid node off its curved face, as a share of the local radius,
/// that the general road takes to keep an element valid (measured: at most 2.3 % on the floor-filleted enclosure); a
/// larger one is not taken, and at the last round is refused `MidNodeMove`.
pub const RELAX_MAX_SHARE: f64 = 0.05;

impl VolMesh {
    /// The ten positions of element `e`.
    pub fn element(&self, e: usize) -> [Vec3; 10] {
        let t = &self.tets[e];
        core::array::from_fn(|i| self.nodes[t[i] as usize])
    }

    /// VUGSTUDYNAMES (SR1364): the face slot of [`VolMesh::body`] the durable word `r` names: brep_core's
    /// `Brep::resolve_face`, THE resolver (`SourceGone`, `NoSuch`, `Ambiguous` with the count, `WrongKind` by name).
    pub fn face(&self, r: &Ref) -> Result<u32, NameRefusal> {
        self.body.resolve_face(r)
    }

    /// VUGSTUDYNAMES (SR1364): the durable word of the body face carrying `id` (brep_core's `Brep::face_ref`), for a
    /// result that names a face by its Id (`Ambiguous` for a face a boolean split, `NoSuch` for an Id the body lacks).
    pub fn face_ref(&self, id: Id) -> Result<Ref, NameRefusal> {
        let slot = self.body.faces.iter().position(|f| f.id == id).ok_or(NameRefusal::NoSuch { kind: RefKind::Face })?;
        self.body.face_ref(slot as u32)
    }

    /// VOLMESH-CURVED-JACOBIAN-FLOOR (LEDGER SR1619): the FOLDED elements, those whose scaled Jacobian is under
    /// [`MIN_SCALED_JACOBIAN`]: how many, the least, and that element's centroid. None when every element keeps the floor.
    pub fn folded(&self) -> Option<Folded> {
        let mut out: Option<Folded> = None;
        for e in 0..self.tets.len() {
            let x = self.element(e);
            let j = t10_scaled_jacobian(&x);
            if j < MIN_SCALED_JACOBIAN {
                let f = out.get_or_insert(Folded { count: 0, least: f64::INFINITY, at: Vec3::ZERO });
                f.count += 1;
                if j < f.least {
                    (f.least, f.at) = (j, (x[0] + x[1] + x[2] + x[3]) / 4.0);
                }
            }
        }
        out
    }

    /// VUGSTUDYNAMES (SR1364): the boundary triangles on the body face `slot`, in boundary order.
    pub fn tris_on(&self, slot: u32) -> impl Iterator<Item = &BoundaryTri> + '_ {
        let id = self.body.faces.get(slot as usize).map(|f| f.id);
        self.boundary.iter().filter(move |b| Some(b.face) == id)
    }

    /// VUGSTUDYNAMES (SR1364): the heap this mesh holds, in bytes: every Vec's capacity times its element size, the
    /// body's arena included (its loops' and faces' own lists, each face source's boxes). A caller's byte budget takes
    /// the mesh off before the study's own allocations (doc_core `solve_study`).
    pub fn heap_bytes(&self) -> usize {
        use core::mem::size_of;
        let b = &self.body;
        let v = |cap: usize, sz: usize| cap.saturating_mul(sz);
        let mut n = v(self.nodes.capacity(), size_of::<Vec3>())
            + v(self.tets.capacity(), size_of::<[u32; 10]>())
            + v(self.boundary.capacity(), size_of::<BoundaryTri>())
            + v(b.vertices.capacity(), size_of::<brep_core::Vertex>())
            + v(b.edges.capacity(), size_of::<brep_core::Edge>())
            + v(b.coedges.capacity(), size_of::<brep_core::CoEdge>())
            + v(b.loops.capacity(), size_of::<brep_core::Loop>())
            + v(b.faces.capacity(), size_of::<brep_core::Face>())
            + v(b.shells.capacity(), size_of::<brep_core::Shell>())
            + v(b.solids.capacity(), size_of::<brep_core::Solid>());
        n += b.loops.iter().map(|l| v(l.coedges.capacity(), size_of::<u32>())).sum::<usize>();
        n += b.shells.iter().map(|s| v(s.faces.capacity(), size_of::<u32>())).sum::<usize>();
        n += b.solids.iter().map(|s| v(s.shells.capacity(), size_of::<u32>())).sum::<usize>();
        n += v(self.moved.capacity(), size_of::<OffSurface>()); // VOLMESH-THIN-FILLET (SR1555)
        for f in &b.faces {
            n += v(f.inner.capacity(), size_of::<u32>()) + v(f.also.capacity(), size_of::<brep_core::Source>());
            n += source_heap(&f.src) + f.also.iter().map(source_heap).sum::<usize>();
        }
        n
    }
}

/// The heap a brep_core `Source` owns behind its boxes (and the lists inside an edge or vertex reference).
fn source_heap(s: &brep_core::Source) -> usize {
    use brep_core::Source;
    use core::mem::size_of;
    let edge = |e: &brep_core::EdgeRef| -> usize {
        let mut n = e.faces.iter().map(source_heap).sum::<usize>();
        if let Some(ends) = &e.ends {
            n += ends.iter().map(vertex_heap).sum::<usize>();
        }
        n
    };
    match s {
        Source::Name(_) | Source::Swept { .. } => 0,
        Source::Operand { of, .. } | Source::Instance { of, .. } | Source::Mirror { of } => size_of::<Source>() + source_heap(of),
        Source::Inner { of } => size_of::<Source>() + source_heap(of), // SHELL (SR1552): a shell's inside face
        Source::Blend { edge: e, .. } => size_of::<brep_core::EdgeRef>() + edge(e),
        Source::Corner { vertex, .. } => size_of::<brep_core::VertexRef>() + vertex_heap(vertex),
    }
}

fn vertex_heap(v: &brep_core::VertexRef) -> usize {
    v.ring.capacity().saturating_mul(core::mem::size_of::<brep_core::Source>()) + v.ring.iter().map(source_heap).sum::<usize>()
}

/// VUGSTUDYNAMES (SR1364): brep_core's refusal of a face word in a person's words.
pub fn why_words(why: &NameRefusal) -> String {
    match why {
        NameRefusal::SourceGone { src } => alloc::format!("{} is on no face of the body", Ref::Face(src.clone()).to_word()),
        NameRefusal::NoSuch { .. } => String::from("no face of the body is where the word says"),
        NameRefusal::Ambiguous { count, .. } => alloc::format!("it names {count} faces"),
        NameRefusal::WrongKind { got, .. } => alloc::format!("the word names {}, not a face", match got {
            RefKind::Vertex => "a vertex",
            RefKind::Edge => "an edge",
            RefKind::Face => "a face",
        }),
        NameRefusal::NotManifold { .. } => String::from("the walk around a vertex it needs does not close"),
    }
}

/// VUGSTUDYNAMES (SR1364): THE face lookup of a size field's word on the tag body: `Ambiguous` is [`Refusal::AmbiguousFace`]
/// with the count, every other refusal [`Refusal::NoSuchFace`] with brep_core's reason.
pub(crate) fn face_slot(body: &Brep, r: &Ref) -> Result<u32, Refusal> {
    body.resolve_face(r).map_err(|why| match why {
        NameRefusal::Ambiguous { count, .. } => Refusal::AmbiguousFace { face: r.clone(), count },
        why => Refusal::NoSuchFace { face: r.clone(), why },
    })
}

/// A swept mesh: the volume mesh (its `body` the body it is tagged against) and the 2D mesh it was swept from.
/// VUGSTUDYNAMES (SR1364): the former `body` field is `mesh.body` (one copy).
#[derive(Clone, Debug)]
pub struct SweptMesh {
    pub mesh: VolMesh,
    pub plane: Tri2,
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
    sweep_sized(sweep, params, field, None, tol)
}

/// THE swept road. `tag`: the caller's body (VUGSTUDYNAMES, SR1364: [`mesh_body_sized`]'s, whose faces are the replay's
/// by (Name, surface)): the size field's words resolve on it and the boundary is tagged with its face Ids; None: the
/// replay is the tag body.
fn sweep_sized(sweep: &Sweep, params: &MeshParams, field: &SizeField, tag: Option<&Brep>, tol: Tol) -> Result<SweptMesh, Refusal> {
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
        let named = replay_sizes(tag.unwrap_or(&body), &body, field)?;
        let f = size::resolve(&segs, &map, &body, field, &named, h, tol)?;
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
    let mut boundary = tag::boundary(&plane, &map, &built, &nodes, &tets, &segs, &body, tol)?;
    let body = match tag {
        None => body,
        Some(t) => {
            tag::retag(&mut boundary, &body, t)?;
            t.clone()
        }
    };
    let corners = built.nodes.len() as u32;
    let mesh = VolMesh { nodes, corners, tets, boundary, body, moved: Vec::new() };
    let stats = stats::measure(&mesh, &plane, &vols, body_volume);
    Ok(SweptMesh { mesh, plane, stats, h, field: resolved })
}

/// VUGSTUDYNAMES (SR1364): each size-field word resolved on the tag body ([`face_slot`]), then that face found on the
/// sweep's replay by its (Name, surface): the replay Name size.rs reads, one per entry of `field.faces`.
fn replay_sizes(tag: &Brep, replay: &Brep, field: &SizeField) -> Result<Vec<Name>, Refusal> {
    let mut out = Vec::with_capacity(field.faces.len());
    for fs in &field.faces {
        let f = &tag.faces[face_slot(tag, &fs.face)? as usize];
        let hit = replay.faces.iter().find(|x| x.name == f.name && x.surface == f.surface);
        let none = || Refusal::NoSuchFace { face: fs.face.clone(), why: NameRefusal::NoSuch { kind: RefKind::Face } };
        out.push(hit.ok_or_else(none)?.name);
    }
    Ok(out)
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
        Ok(BodyMesh::Swept(sweep_sized(sweep, params, field, Some(body), tol)?))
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

/// VOLMESH-FORECAST (LEDGER SR1542): what a general mesh will cost, said BEFORE its first round ([`general_forecast`]):
/// the element estimate with the walls the protection check reads on the first surface in the size field, and those walls,
/// the thinnest first. An estimate, never a promise: the faces say "about".
#[derive(Clone, Debug, PartialEq)]
pub struct Forecast {
    pub elements: u64,
    pub walls: Vec<WallNote>,
}

/// One wall the forecast read: its two faces by their durable words, how thick, where, the element size it asks.
/// FORECAST-FACE-WORDS (LEDGER SR1564): `ids` the two faces' brep `Id`s (in `faces`' order), for a caller that spells them
/// in the document's own words.
#[derive(Clone, Debug, PartialEq)]
pub struct WallNote {
    pub faces: [String; 2],
    pub ids: [Id; 2],
    pub gap: f64,
    pub at: Vec3,
    pub h: f64,
}

/// VOLMESH-FORECAST (LEDGER SR1542): the forecast of [`mesh_general`] on `body`: the road's set-up, ONE surface mesh and
/// the protection check (the same functions the rounds run), its sources in the field, then the a-priori estimate. Past
/// `params.max_elements` it refuses [`Refusal::ThinWall`] naming the thinnest wall (else `TooLarge`) before any round.
pub fn general_forecast(body: &Brep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<Forecast, Refusal> {
    general::forecast(body, params, field, tol)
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
    /// VOLMESH-LIP (SR1565): the boundary splits withheld to settle the surface (its chains frozen at the reconciliation
    /// cap); 0 when it settled by itself.
    pub frozen: u32,
    pub surface_nodes: u32,
    pub interior_points: u32,
    pub quality_inserted: u32,
    /// Interior vertices the sliver step moved.
    pub relocated: u32,
    /// Chord slivers the sliver step peeled off a cylinder face.
    pub peeled: u32,
    /// Interior vertex moves that untangled a curved element its surface mid nodes inverted.
    pub untangled: u32,
    /// SR1618, SR1619: interior vertex moves that raised a valid element's angle or scaled Jacobian (`mend`).
    pub mended: u32,
    /// SEAM-FLAP (LEDGER SR1672): the points put under elements nothing free could raise (`curved::under`).
    pub put: u32,
    /// The elements those points added (each leaves as many as the faces of the hole it was put in).
    pub put_elements: i32,
    /// VOLMESH-THIN-FILLET (SR1555): flaps on a curved face that its mid nodes inverted, peeled at any dihedral.
    pub peeled_inverted: u32,
    /// VOLMESH-THIN-FILLET (SR1555): mid nodes moved off their curved face (`VolMesh::moved`), the largest move (mm)
    /// and the largest as a share of the local radius.
    pub relaxed: u32,
    pub relax_max: f64,
    pub relax_share: f64,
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
        )?;
        if self.frozen > 0 { write!(f, ", {} boundary splits withheld to settle the surface", self.frozen) } else { Ok(()) }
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
