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
mod profile;
pub mod quadratic;
pub mod rule;
mod stats;
mod sweep;
mod tag;

use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_4, TAU};

pub use brep_core::{Brep, Frame, Id, Name, OpKind};
pub use geom_core::{Tol, Vec2, Vec3};
pub use quadratic::{t6_area, t10_check, t10_volume};
pub use sketch_core::{EntityId, Profile};
pub use stats::Stats;

/// The refinement's quality bound: every output triangle's smallest angle is at least this (Ruppert's algorithm
/// terminates for bounds below 20.7 degrees when no input corner is sharper than [`MIN_CORNER_DEG`]).
pub const MIN_ANGLE_DEG: f64 = 20.0;
/// The largest arc of its circle a curved element edge may span (45 degrees): the bound the quadratic-geometry
/// error is stated for (the deficit of one piece is r^2 phi^5 / 960 to leading order).
pub const MAX_ARC_STEP: f64 = FRAC_PI_4;
/// The sharpest input corner the refinement accepts; a sharper one refuses [`Refusal::SharpCorner`].
pub const MIN_CORNER_DEG: f64 = 60.0;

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
}

impl SweptMesh {
    /// The statistics a caller prints (`Display` gives the one line both faces show).
    pub fn stats(&self) -> Stats {
        self.stats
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
    let pieces = profile::pieces(&segs, &counts, tol)?;
    cdt::refine(&segs, &pieces, h, max_triangles, 1, tol)
}

/// Mesh the body `sweep` makes: validate, estimate, replay through brep_core, triangulate, sweep, quadratic nodes,
/// tag, measure (in that order; the first refusal returns).
pub fn mesh_sweep(sweep: &Sweep, params: &MeshParams, tol: Tol) -> Result<SweptMesh, Refusal> {
    let h = params.h;
    check_h(h)?;
    if params.max_elements == 0 {
        return Err(Refusal::BadParam("budget"));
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
    let layers = map.layers(&segs, h, tol)?;
    let counts = profile::piece_counts(&segs, h, tol)?;
    let est = profile::estimate(&segs, &counts, h, 3 * layers as u64);
    if est > params.max_elements {
        return Err(Refusal::TooLarge { elements: est, budget: params.max_elements });
    }
    let body = replay(sweep, tol)?;
    let body_volume = brep_core::properties(&body, tol)?.volume;
    let pieces = profile::pieces(&segs, &counts, tol)?;
    let plane = cdt::refine(&segs, &pieces, h, params.max_elements, 3 * layers as u64, tol)?;
    let built = sweep::build(&plane, &map, layers, tol)?;
    let (nodes, tets, vols) = quadratic::complete(&plane, &map, &built)?;
    let boundary = tag::boundary(&plane, &map, &built, &nodes, &tets, &segs, &body, tol)?;
    let corners = built.nodes.len() as u32;
    let mesh = VolMesh { nodes, corners, tets, boundary };
    let stats = stats::measure(&mesh, &plane, &vols, body_volume);
    Ok(SweptMesh { mesh, plane, body, stats })
}

/// Mesh `body`, which the caller says is the single sweep `sweep`: every face, edge and vertex of the body must carry
/// the sweep's operation and the body's faces (name and surface) must be the replay's, else [`Refusal::NotSwept`] (a filleted or
/// boolean body waits for the general mesher, VOLMESH-GENERAL); then [`mesh_sweep`].
pub fn mesh_body(body: &Brep, sweep: &Sweep, params: &MeshParams, tol: Tol) -> Result<SweptMesh, Refusal> {
    let op = sweep.op();
    tag::check_ops(body, op)?;
    tag::check_names(body, &replay(sweep, tol)?, op)?;
    mesh_sweep(sweep, params, tol)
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
