// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The linear static study on one solid body (VUGFEASTATIC, LEDGER SR1333; plan arc A5, §3.2).
//!
//! UNITS: the consistent mm-N-s-tonne system (plan §3.1): lengths mm, forces N, stress and pressure MPa = N/mm², density
//! t/mm³ (material_core's internal unit), accelerations mm/s² (gravity 9810), energy N mm.
//!
//! A study is a [`VolMesh`] (volmesh_core, the C3D10 order), one material with its optional build orientation, the
//! supports and loads on brep faces named by their durable brep_core [`Ref`] (VUGSTUDYNAMES, SR1364: resolved by
//! `Brep::resolve_face` on the body the mesh carries, `VolMesh::face`), and the solve parameters, all the
//! caller's (none is a hidden constant): the road, PCG's stop and iteration cap, the balance tolerance, the byte budget
//! and the `Tol` every geometric comparison takes (BP-vug-2).
//!
//! * Supports. `Fixed`: all three DOF of every node of the face. `Roller`: the face-normal DOF only (symmetry planes,
//!   frictionless sliding), on a planar face its normal and, VUGFEASUPPORTS (LEDGER SR1349), on a CYLINDRICAL face the
//!   radial direction (a frictionless pin); any other face refuses `RollerNotPlanar`. `Point`: the flagged axes of the
//!   node at a point. `Cylinder`: radial / axial / tangential in each node's frame from the face's fitted axis
//!   (`crate::cylinder`), `NotCylindrical` otherwise. PRESCRIBED (FEA-PRESCRIBED, SR1349): `Moved` (a face translated
//!   rigidly), `CylinderMoved` (a cylinder face slid along its axis), `PointMoved`; through the same elimination
//!   (crate::solve), with the reactions, the balance and the energy identity restated for them (crate::result).
//! * VUGFEASUPPORTS (LEDGER SR1349): `Bearing` (a pin's force on the half of a hole wall facing it, the cosine pressure),
//!   `Remote` (a force acting at a point off the face) and `Moment` (a couple), each carried by the face as a traction
//!   whose resultants the nodal loads reproduce to rounding (crate::load).
//! * `Force` is a total vector spread as a UNIFORM traction over the face (its area by the same quadrature the traction
//!   integrates, so the assembled total equals the given vector to rounding); a uniform traction applies no moment about
//!   the face's centroid. `Pressure` is the follower load, positive INTO the body. `Gravity` is the body force ρ g with
//!   ρ from material_core.
//! * [`run`]: resolve the names, build the per-node support frames, refuse a disconnected mesh, refuse a body the
//!   supports do not hold (both before any assembly), assemble, solve on the road the budget allows, recover the results,
//!   check the balance. Every unsupported input is a named [`FeaError`].

use alloc::vec;
use alloc::vec::Vec;

use geom_core::linalg::Precond;
use geom_core::{Mat3, Tol, Vec3};
use material_core::{Material, Process};
use volmesh_core::{Id, Ref, VolMesh};

use crate::FeaError;
use crate::assemble::{Mats, constitutive};
use crate::load::{bearing_coefficients, bearing_traction, body_force, face_pressure, face_traction, face_traction_field, remote_traction};
use crate::result::{self, StudyResult};
use crate::shape::Order;
use crate::solve;
use crate::support::{self, FreeMode};

/// The balance tolerance the benchmarks pass (plan §3.2: reactions balance the loads to 1e-9 relative). A documented
/// default for [`Study::balance_rel`], not a constant the core applies on its own.
pub const BALANCE_REL: f64 = 1e-9;
/// PCG's stop the benchmarks pass: the true relative residual. Below a floor no preconditioner moves, a stop is refused
/// `NotConverged`, never returned: the problem's own rounding floor, about eps ||K|| ||u|| / ||f|| (<= eps cond_2(K)),
/// which every road attains and none beats (VUGFEASTREAM measured it at 6.8e-10 on the 17,568-DOF cantilever, where the
/// envelope's own residual is 7.9e-10 and PCG stalls near 1.2e-10 to 1.6e-10 with either preconditioner; on the Lamé and
/// Kirsch systems it is 2e-13 to 3e-12 and 1e-11 is reached). A documented default for [`Study::pcg_rel_tol`].
pub const PCG_REL_TOL: f64 = 1e-9;
/// FEA-BALANCE-PCG-MARGIN (LEDGER SR1472): PCG stops on |r|_2 <= tol |f|_2, the balance check on the residual's rigid
/// projection over Σ |f_i|: two norms, so an answer at the stop can miss a balance tolerance EQUAL to the stop by
/// rounding (measured: the 20,460-DOF L-bracket, force_rel 1.02e-9 against 1e-9). When a PCG answer misses the balance
/// check by no more than this margin times the tolerance (a rounding miss; a larger one is a loose stop, refused at once),
/// the study is solved ONCE more with the stop divided by this margin; only if that answer misses too (or the
/// tighter stop is below the problem's rounding floor: `NotConverged`) is the FIRST `Unbalanced` returned. Every answer
/// that passes the first time is the same bits as before; `Cost::rebalanced` says when the re-solve answered.
pub const BALANCE_MARGIN: f64 = 10.0;
/// FEA-SCALE SR1470 (C8): smoothed aggregation's PCG iteration cap; past it the study falls back to IC(0) and says so
/// (`Cost::fell_back`). A documented default for [`Study::sa_max_iter`].
///
/// DERIVATION, THE THIN-PART WORST CASE (tests/sr1470_thin.rs, release): solids take 49-60 iterations; a thin plate
/// bent by an end load (120 x 60, the near end fixed, h 6, 15,894 DOF, the load scaled by t^3 so the tip stays near
/// 3.43 mm) takes, to its rounding floor (geom_core `FLOOR_K`), on smoothed aggregation:
///
/// | thickness | t / span | iterations | true residual at the floor | backward error |
/// |---|---|---|---|---|
/// | 2 mm | 1/60 | 542 | 2.3e-8 | 1.23 eps |
/// | 1.5 mm | 1/80 | 761 | 8.0e-8 | 1.50 eps |
/// | 1 mm | 1/120 | 1,235 | 5.0e-7 | 3.04 eps |
/// | 0.75 mm | 1/160 | 1,789 | 1.7e-6 | 2.84 eps |
/// | 0.5 mm | 1/240 | 3,506 | 1.2e-5 | 3.89 eps |
///
/// It passes 500 at 1/60 and grows as about 1 / t; it fails nowhere down to 1/240. IC(0), the fallback, is slower on
/// every one (the 1/60 plate in steel: 4,453 iterations), so the cap stops only a hierarchy that is not converging:
/// 5,000, 1.43 times the thinnest measured.
pub const SA_MAX_ITER: usize = 5000;
/// The progress words' scale: up to this many envelope multiply-adds is "seconds" (about 1.3 s at the measured
/// 1.6e9 a second), up to 100 times it "minutes". FEA-SCALE SR1470 parted it from `ENVELOPE_FLOPS` (SR1407's 2e9, the
/// same number until the road boundary moved to 7e8) so the words a person reads did not change with the road rule.
pub const WORK_SECONDS: f64 = 2e9;
/// The fewest element edges a face may carry across its smallest extent before it is flagged `MeshTooCoarse` (plan §3.3:
/// "thinner than two T10 elements across"). A documented default for [`Study::min_across`].
pub const MIN_ACROSS: usize = 2;
/// The fewest element edges per quarter turn of a curved face before it is flagged `MeshTooCoarse`: the smallest count
/// at which SR1333's Kirsch Kt measured within 5 % (−3.6 % at 4; −6.5 % at 3, −13.4 % at 2), NOT a count at which a stress
/// raiser is resolved — the plan asks 16 for 3 %, which needs a graded mesh (VOLMESH-GRADED). A documented default for
/// [`Study::min_per_quarter`].
pub const MIN_PER_QUARTER: usize = 4;
/// The margin (degrees) past 90 at which a roller edge meeting a free face is singular-suspect: about six times the
/// largest error measured on a true right angle (0.81 degrees, the quadratic normal at a 45-degree arc piece); the
/// singularity's order falls to zero as the angle tends to 90 (Williams 1952). A documented default for
/// [`Study::roller_edge_deg`].
pub const ROLLER_EDGE_DEG: f64 = 5.0;
/// The outside-linear strain test: the peak uniaxial-equivalent strain σ_vm / E past this many yield strains S_y / E
/// (plan §3.3: "peak strain past the yield strain"). A documented default for [`Study::linear_strain`].
pub const LINEAR_STRAIN: f64 = 1.0;
/// The outside-linear displacement test: the peak displacement past this fraction of the body's bounding diagonal (plan
/// §3.3: "a displacement past 1 % of the body's size"). A documented default for [`Study::linear_displacement`].
pub const LINEAR_DISPLACEMENT: f64 = 0.01;

/// A support on the body. The face supports name a brep face; the cylinder ones fit the face's axis and radius from its
/// own nodes ([`crate::cylinder`]) and refuse `NotCylindrical` when it is not a cylinder.
#[derive(Clone, Debug, PartialEq)]
pub enum Support {
    /// All three displacements zero on every node of the face.
    Fixed { face: Ref },
    /// The displacement along the face's NORMAL zero, the rest free (a symmetry plane, frictionless contact): on a
    /// planar face its plane normal, on a cylindrical face the radial direction at each node (a frictionless pin through
    /// a hole, a shaft in a plain bearing: the same as `Cylinder { radial: true, axial: false, tangential: false }`,
    /// VUGFEASUPPORTS). A face that is neither refuses `RollerNotPlanar`.
    Roller { face: Ref },
    /// The flagged axes (x, y, z) of the node within `Tol.lin` of `at` held.
    Point { at: Vec3, axes: [bool; 3] },
    /// A pin or bearing on a cylindrical face (a hole wall or a shaft): in each node's own frame from the fitted axis,
    /// the radial direction held when `radial`, the axial when `axial`, the tangential (rotation about the axis) when
    /// `tangential`. A frictionless pin is radial only; a pin with a head and a nut adds axial; a keyed or bonded shaft
    /// adds tangential.
    Cylinder { face: Ref, radial: bool, axial: bool, tangential: bool },
    /// The face translated rigidly by `by` (mm): all three displacements of every node prescribed (a gripped end
    /// pushed or pulled).
    Moved { face: Ref, by: Vec3 },
    /// A cylinder support whose AXIAL displacement is prescribed: the face slides along its fitted axis by `by` (which
    /// must lie along the axis within `Tol.ang`, else `MovedOffAxis`); radial and tangential held at zero when flagged.
    CylinderMoved { face: Ref, radial: bool, tangential: bool, by: Vec3 },
    /// The flagged axes of the node within `Tol.lin` of `at` held at `by`'s components (a component on an unflagged
    /// axis must be zero, else `MovedFree`).
    PointMoved { at: Vec3, axes: [bool; 3], by: Vec3 },
}

impl Support {
    /// The face a face support names (None for the point supports).
    pub fn face(&self) -> Option<&Ref> {
        match self {
            Support::Fixed { face }
            | Support::Roller { face }
            | Support::Cylinder { face, .. }
            | Support::Moved { face, .. }
            | Support::CylinderMoved { face, .. } => Some(face),
            Support::Point { .. } | Support::PointMoved { .. } => None,
        }
    }
}

impl Support {
    /// Whether it moves what it holds.
    pub fn moves(&self) -> bool {
        matches!(self, Support::Moved { .. } | Support::CylinderMoved { .. } | Support::PointMoved { .. })
    }
}

/// A load on the body.
#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    /// A total force (N) spread as a uniform traction over the face.
    Force { face: Ref, total: Vec3 },
    /// A pressure (MPa), positive into the body, following the (curved) face normal.
    Pressure { face: Ref, p: f64 },
    /// An acceleration (mm/s²); the body force is ρ g.
    Gravity { g: Vec3 },
    /// A force (N) carried through a pin or a shaft by the half of a CYLINDRICAL face facing it: the cosine bearing
    /// pressure p0 cos θ over |θ| < 90 degrees about the force (crate::load `bearing_pressure`), its resultant exactly
    /// `total` and its moment about the fitted axis zero. A component along the axis refuses `BearingAlongAxis`.
    Bearing { face: Ref, total: Vec3 },
    /// A force (N) acting at the point `at` (a lever, a bracket arm), carried by the face as the least-squares traction
    /// with the same resultant force and moment about any point (crate::load `remote_traction`).
    Remote { face: Ref, force: Vec3, at: Vec3 },
    /// A couple (N mm) carried by the face as the least-squares traction with zero resultant force.
    Moment { face: Ref, moment: Vec3 },
    /// FEA-THERMAL (SR1518): a UNIFORM temperature change (K) from the temperature the part was made at (crate::thermal):
    /// the material's expansion as a load, every stress D (eps − eps_th). Static studies only.
    Temperature { delta: f64 },
}

impl Load {
    /// The face a face load names (None for gravity).
    pub fn face(&self) -> Option<&Ref> {
        match self {
            Load::Force { face, .. }
            | Load::Pressure { face, .. }
            | Load::Bearing { face, .. }
            | Load::Remote { face, .. }
            | Load::Moment { face, .. } => Some(face),
            Load::Gravity { .. } | Load::Temperature { .. } => None,
        }
    }
}

/// FEAROUNDHOLE (LEDGER SR1407): the stage a study is in, as [`run_watched`] reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// Element stiffnesses into K.
    Assembling,
    /// The envelope Cholesky (the direct road).
    Factoring,
    /// PCG (with its incomplete factor first under IC(0)).
    Iterating,
    /// Stresses, the reactions, the balance and the error estimate.
    Recovering,
    /// FEA-KINDS (SR1492): LOBPCG's steps for the natural modes.
    Modes { step: usize },
    /// FEA-KINDS (SR1493): LOBPCG's steps for the buckling modes.
    Buckles { step: usize },
    /// FEA-CONDUCTION (SR1736): the temperatures ([`crate::heat`]).
    Heating,
    /// FEA-BOLT (SR1840): a joint reduced to the corners of its contact faces.
    Reducing,
    /// FEA-BOLT (SR1840): step `step` of `of` on them, after `sweeps` sweeps.
    Stepping { step: usize, of: usize, sweeps: usize },
}

impl Stage {
    /// The stage in the words a face shows ("assembling the stiffness", ...).
    pub fn words(&self) -> &'static str {
        match self {
            Stage::Assembling => "assembling the stiffness",
            Stage::Factoring => "factoring the stiffness (the direct solve)",
            Stage::Iterating => "solving (iterating)",
            Stage::Recovering => "recovering the stresses and the error estimate",
            Stage::Modes { .. } => "finding the mode shapes",
            Stage::Buckles { .. } => "finding the buckling modes",
            Stage::Heating => "finding the temperatures",
            Stage::Reducing => "reducing the joint to the corners of its faces",
            Stage::Stepping { .. } => "putting the loads on in their order",
        }
    }
}

/// FEAROUNDHOLE (LEDGER SR1407): what [`run_watched`] tells its caller: the stage, the fraction of it done (never
/// decreasing within a stage; None where the stage cannot tell), and on the direct road the factor's predicted
/// multiply-adds (geom_core `EnvelopePlan::flops`), stated BEFORE the factor starts, so a caller who forced the envelope
/// on a large study sees its cost up front ([`Progress::words`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub stage: Stage,
    pub fraction: Option<f64>,
    pub work: Option<f64>,
}

impl Progress {
    /// The stage, its percentage, and for the direct road its predicted work in words: "about N multiply-adds: <class>"
    /// with the class from the measured release rate (1.6e9 multiply-adds a second on the SR1407 machine; a debug build
    /// about 23 times slower): up to [`WORK_SECONDS`] "seconds", up to 100 x it "minutes", past that "tens of minutes or
    /// more".
    pub fn words(&self) -> alloc::string::String {
        let mut s = alloc::string::String::from(self.stage.words());
        let stepped = matches!(self.stage, Stage::Modes { .. } | Stage::Buckles { .. });
        if let Stage::Modes { step } | Stage::Buckles { step } = self.stage {
            s.push_str(&alloc::format!(": step {step}"));
            if self.work.is_none() {
                return s;
            }
        }
        if let Stage::Stepping { step, of, sweeps } = self.stage {
            s.push_str(&alloc::format!(": step {step} of {of}"));
            if sweeps > crate::contact::EXPECTED_SWEEPS {
                s.push_str(&alloc::format!(", still going: {sweeps} sweeps where {} were expected; it is refused at {}", crate::contact::EXPECTED_SWEEPS, crate::contact::MOST_SWEEPS));
            }
        }
        // FEA-CHECK-CAP (SR1519): a buckling step that states its work (the direct check's factor) says it too.
        if let (Some(f), false) = (self.fraction, stepped) {
            s.push_str(&alloc::format!(", {:.0} %", 100.0 * f));
        }
        if let Some(w) = self.work {
            let class = if w <= WORK_SECONDS {
                "seconds"
            } else if w <= 100.0 * WORK_SECONDS {
                "minutes"
            } else {
                "tens of minutes or more"
            };
            s.push_str(&alloc::format!(" (about {w:.1e} multiply-adds: {class})"));
        }
        s
    }
}

/// Which of geom_core's sparse roads solves the constrained system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Road {
    /// The envelope Cholesky after RCM when its bytes fit what is left of the budget, else PCG.
    Auto,
    /// The envelope (skyline) Cholesky after reverse Cuthill-McKee: exact to rounding.
    Envelope,
    /// Preconditioned conjugate gradient with the study's `precond`, to `pcg_rel_tol`.
    Pcg,
}

/// One linear static study. Every field is the caller's; [`Study::new`] fills the documented defaults.
#[derive(Clone, Debug)]
pub struct Study<'a> {
    pub mesh: &'a VolMesh,
    /// FEA-KINDS (SR1492): what the study computes; [`Study::new`] sets `Kind::Static` ([`crate::run`]'s, unchanged).
    pub kind: crate::kinds::Kind,
    /// T10 (the default and the element of record); T4 runs the same mesh's corner tetrahedra on nodes 0..corners, kept
    /// only as the documented counter-example (plan §3.2).
    pub order: Order,
    pub material: &'a Material,
    /// The build orientation: the rotation taking material-frame vectors to part-frame vectors (`constitutive`).
    pub build: Option<Mat3>,
    /// How the part is made, for the design strength (material_core).
    pub process: Process,
    pub supports: Vec<Support>,
    pub loads: Vec<Load>,
    pub road: Road,
    /// PCG's preconditioner. FEA-SCALE SR1470: `Precond::Sa`, smoothed aggregation on the natural-order constrained
    /// system (the default: SR1469 measured 49-60 iterations flat with size on solids against IC(0)'s 250-993, 4.0 to
    /// 5.7 times faster at 300k-500k DOF; it falls back to IC(0) when it cannot answer, `Cost::fell_back`); or
    /// `Precond::Ic0` (VUGFEASTREAM), the zero-fill incomplete Cholesky in the reverse Cuthill-McKee order of K's pattern
    /// (the default before SR1470), with the shift schedule `IC0_SHIFTS`; or `Precond::Jacobi3`, 3x3 block-Jacobi in node
    /// order (three values per DOF, SR1333's road bit for bit). A caller forces one with `road = Road::Pcg`.
    pub precond: Precond,
    /// FEA-SCALE SR1470: smoothed aggregation's PCG iteration cap ([`SA_MAX_ITER`]); past it, IC(0).
    pub sa_max_iter: usize,
    /// PCG's stop: the true relative residual (geom_core `Pcg::rel_tol`).
    pub pcg_rel_tol: f64,
    /// PCG's iteration cap (geom_core `Pcg::max_iter`); [`Study::new`] sets 4 x the DOF count.
    pub pcg_max_iter: usize,
    /// The balance tolerance (relative) past which a result refuses `Unbalanced`.
    pub balance_rel: f64,
    /// The bytes the whole study may allocate (assembly, the constrained system, the road), checked before allocating.
    pub budget: usize,
    pub tol: Tol,
    /// `MeshTooCoarse` when a face carries fewer element edges across its smallest extent (0: never).
    pub min_across: usize,
    /// `MeshTooCoarse` when a curved face carries fewer element edges per quarter turn (0: never).
    pub min_per_quarter: usize,
    /// A roller edge meeting a free face at more than 90 + this many degrees is singular-suspect (`on_support`).
    pub roller_edge_deg: f64,
    /// Outside linear when the peak σ_vm / E exceeds this many yield strains S_y / E.
    pub linear_strain: f64,
    /// Outside linear when the peak displacement exceeds this fraction of the bounding diagonal.
    pub linear_displacement: f64,
    /// FEA-MULTIMATERIAL (LEDGER SR1586): the bodies of a bonded study's whole ([`crate::bonded`] builds it); None: one body.
    pub(crate) parts: Option<&'a crate::bonded::Parts<'a>>,
    /// FEA-CONTACT (SR1634): the pairs of a study whose bodies touch without being glued; None: no contact.
    pub(crate) contacts: Option<&'a crate::contact::Contacts>,
    /// FEA-CONDUCTION (SR1736): how warm each place is ([`crate::heat::Temperatures::whole`]), a load beside `loads`; None: one
    /// temperature all over.
    pub heat: Option<crate::heat::Temps<'a>>,
}

impl<'a> Study<'a> {
    /// A T10 study of `mesh` in `material` with no supports or loads, the Auto road, smoothed aggregation (SR1470,
    /// [`SA_MAX_ITER`]), [`PCG_REL_TOL`], 4 x DOF PCG
    /// iterations, [`BALANCE_REL`], an unlimited budget, a solid part, and the documented defaults [`MIN_ACROSS`],
    /// [`MIN_PER_QUARTER`], [`ROLLER_EDGE_DEG`], [`LINEAR_STRAIN`], [`LINEAR_DISPLACEMENT`].
    pub fn new(mesh: &'a VolMesh, material: &'a Material, tol: Tol) -> Study<'a> {
        Study {
            mesh,
            kind: crate::kinds::Kind::Static,
            order: Order::T10,
            material,
            build: None,
            process: Process::Solid,
            supports: Vec::new(),
            loads: Vec::new(),
            road: Road::Auto,
            precond: Precond::Sa,
            sa_max_iter: SA_MAX_ITER,
            pcg_rel_tol: PCG_REL_TOL,
            pcg_max_iter: 4 * 3 * mesh.nodes.len(),
            balance_rel: BALANCE_REL,
            budget: usize::MAX,
            tol,
            min_across: MIN_ACROSS,
            min_per_quarter: MIN_PER_QUARTER,
            roller_edge_deg: ROLLER_EDGE_DEG,
            linear_strain: LINEAR_STRAIN,
            linear_displacement: LINEAR_DISPLACEMENT,
            parts: None,
            contacts: None,
            heat: None,
        }
    }

    /// THE face a support's or load's word names (`crate::support::face_id`), on a bonded study's whole on the body the
    /// item is on.
    pub(crate) fn face_id(&self, r: &Ref, item: &'static str, index: usize) -> Result<Id, FeaError> {
        match self.parts {
            None => support::face_id(self.mesh, r, item, index),
            Some(p) => p.face_id(r, item, index),
        }
    }

    /// The face `r` names on body `b`.
    pub(crate) fn face_on(&self, b: usize, r: &Ref, item: &'static str, index: usize) -> Result<Id, FeaError> {
        match self.parts {
            None => support::face_id(self.mesh, r, item, index),
            Some(p) => p.face_on(b, r, item, index),
        }
    }

    /// Whether the boundary face `id` is of body `b`.
    pub(crate) fn on_body(&self, b: usize, id: Id) -> bool {
        self.parts.is_none() || crate::bonded::body_of_face(id) == b
    }

    /// Each body's material and build orientation (one body: the study's own).
    pub(crate) fn materials(&self) -> Vec<(&'a Material, Option<Mat3>)> {
        match self.parts {
            None => vec![(self.material, self.build)],
            Some(p) => p.bodies.iter().map(|b| (b.material, b.build)).collect(),
        }
    }

    /// The body element `e` is in (0 on one body).
    pub(crate) fn body_of(&self, e: usize) -> usize {
        self.parts.map_or(0, |p| p.of[e] as usize)
    }

    /// Every element's stiffness.
    pub(crate) fn mats(&self) -> Result<Mats, FeaError> {
        let Some(p) = self.parts else {
            return Ok(Mats { first: constitutive(self.material, self.build.as_ref())?, more: Vec::new(), of: Vec::new() });
        };
        let of = |b: &crate::bonded::BondedBody| constitutive(b.material, b.build.as_ref());
        let more = p.bodies[1..].iter().map(of).collect::<Result<Vec<_>, _>>()?;
        Ok(Mats { first: of(&p.bodies[0])?, more, of: p.of.clone() })
    }
}

/// The mesh as the study's element order sees it: the active nodes, the flat connectivity and the boundary faces (3 or
/// 6 nodes each) with the Id of the body face each lies on (VUGSTUDYNAMES, SR1364: `BoundaryTri::face`).
pub(crate) struct Active<'a> {
    pub order: Order,
    pub nodes: &'a [Vec3],
    pub cells: Vec<usize>,
    pub faces: Vec<(Id, [usize; 6])>,
    /// Nodes per boundary face: 3 (T4) or 6 (T10).
    pub face_nodes: usize,
}

impl<'a> Active<'a> {
    pub fn elements(&self) -> usize {
        self.cells.len() / self.order.nodes()
    }
    pub fn dofs(&self) -> usize {
        3 * self.nodes.len()
    }
    pub fn cell(&self, e: usize) -> &[usize] {
        let m = self.order.nodes();
        &self.cells[e * m..(e + 1) * m]
    }
    pub fn coords(&self, e: usize) -> Vec<Vec3> {
        self.cell(e).iter().map(|&i| self.nodes[i]).collect()
    }
    pub fn face_coords(&self, f: &[usize; 6]) -> Vec<Vec3> {
        f[..self.face_nodes].iter().map(|&i| self.nodes[i]).collect()
    }
    /// The bytes this view holds (FEA-RESULT-BYTES): its two vectors' capacities, exact.
    pub fn bytes(&self) -> usize {
        self.cells.capacity().saturating_mul(core::mem::size_of::<usize>())
            .saturating_add(self.faces.capacity().saturating_mul(core::mem::size_of::<(Id, [usize; 6])>()))
    }
}

/// The active view of the study's mesh; every index checked (`NodeOutOfRange` names element and slot).
pub(crate) fn active<'a>(s: &Study<'a>) -> Result<Active<'a>, FeaError> {
    let m = s.mesh;
    let (nodes, k, fk): (&[Vec3], usize, usize) = match s.order {
        Order::T10 => (&m.nodes[..], 10, 6),
        Order::T4 => (&m.nodes[..(m.corners as usize).min(m.nodes.len())], 4, 3),
    };
    let mut cells = Vec::with_capacity(m.tets.len() * k);
    for (e, t) in m.tets.iter().enumerate() {
        for (slot, &n) in t[..k].iter().enumerate() {
            if n as usize >= nodes.len() {
                return Err(FeaError::NodeOutOfRange { element: e, slot, node: n as usize, nodes: nodes.len() });
            }
            cells.push(n as usize);
        }
    }
    let mut faces = Vec::with_capacity(m.boundary.len());
    for (tri, b) in m.boundary.iter().enumerate() {
        let mut f = [0usize; 6];
        for (slot, &n) in b.nodes[..fk].iter().enumerate() {
            if n as usize >= nodes.len() {
                return Err(FeaError::NodeOutOfRange { element: b.element as usize, slot: tri, node: n as usize, nodes: nodes.len() });
            }
            f[slot] = n as usize;
        }
        faces.push((b.face, f));
    }
    Ok(Active { order: s.order, nodes, cells, faces, face_nodes: fk })
}

/// The connectivity and rigid-mode checks alone (what a face shows while supports are picked): `Ok(empty)` when the
/// supports hold the body, `Ok(modes)` naming each free rigid motion, or the refusal of an earlier step (`NoSuchFace`,
/// `LoadOnSupport`, `RollerNotPlanar`, `NotCylindrical`, `NoSuchNode`, `NonFinite`, `MovedOffAxis`, `MovedFree`,
/// `SupportsConflict`, `Disconnected`, `NodeOutOfRange`). A pin's held directions are rows like any other, so one
/// frictionless pin through one hole names the slide along its axis and the turn about it.
///
/// The rank threshold is the study's `Tol.ang`, used here and only here for this: an eigenvalue of the 6x6 support
/// matrix at most `tol.ang` times the largest is a free mode. A mode free in exact arithmetic computes as O(1e-16) of
/// the largest; a held one as about (support spread / body size)², so `tol.ang` (1e-9 by default) separates them unless
/// the supports lie within about sqrt(tol.ang) = 3e-5 of the body size of a degenerate set (a line, a point).
pub fn free_modes(s: &Study) -> Result<Vec<FreeMode>, FeaError> {
    let a = active(s)?;
    let frames = support::frames(s, &a)?;
    support::connected(&a)?;
    Ok(support::rigid_modes(&a, &frames, s.tol))
}

/// The singular-suspect roller edges of the study (what a face marks while supports are picked): every element edge where
/// a roller face meets a face no Fixed or Roller support holds at an interior angle past 90 + `roller_edge_deg` degrees,
/// after the same checks [`free_modes`] runs first (`NoSuchFace`, `LoadOnSupport`, `RollerNotPlanar`, `NoSuchNode`,
/// `NodeOutOfRange`). Their nodes, and the elements touching them, read `on_support` in a result.
pub fn roller_edges(s: &Study) -> Result<Vec<support::RollerEdge>, FeaError> {
    let a = active(s)?;
    let fr = support::frames(s, &a)?;
    Ok(support::roller_edge_list(s, &fr.fits).into_iter().map(|(e, _)| e).filter(|e| e.degrees > 90.0 + s.roller_edge_deg).collect())
}

/// The assembled global load vector (node-major, 3 per active node) and whether a recalled density went into it.
pub(crate) fn loads(s: &Study, a: &Active, faces: &support::Faces) -> Result<(Vec<f64>, bool), FeaError> {
    let mut f = vec![0.0f64; a.dofs()];
    let mut recalled = false;
    let add = |f: &mut [f64], nodes: &[usize], fe: &[f64]| {
        for (k, &node) in nodes.iter().enumerate() {
            for c in 0..3 {
                f[3 * node + c] += fe[3 * k + c];
            }
        }
    };
    for (li, load) in s.loads.iter().enumerate() {
        match *load {
            Load::Force { total, .. } => {
                if !total.is_finite() {
                    return Err(FeaError::NonFinite { what: "load", index: li });
                }
                let tris = &faces.loads[li];
                // The area by the quadrature face_traction integrates: the x total of a unit x traction.
                let mut area = 0.0;
                for &t in tris {
                    let fe = face_traction(&a.face_coords(&a.faces[t].1), Vec3::X)?;
                    area += fe.chunks(3).map(|c| c[0]).sum::<f64>();
                }
                let traction = total * (1.0 / area);
                for &t in tris {
                    let fnodes = &a.faces[t].1[..a.face_nodes];
                    let fe = face_traction(&a.face_coords(&a.faces[t].1), traction)?;
                    add(&mut f, fnodes, &fe);
                }
            }
            Load::Pressure { p, .. } => {
                for &t in &faces.loads[li] {
                    let fnodes = &a.faces[t].1[..a.face_nodes];
                    let fe = face_pressure(&a.face_coords(&a.faces[t].1), p)?;
                    add(&mut f, fnodes, &fe);
                }
            }
            Load::Bearing { total, ref face } => {
                if !total.is_finite() {
                    return Err(FeaError::NonFinite { what: "load", index: li });
                }
                // The fit and the axial refusal ran in `support::frames`.
                let c = faces.fits.get(li).copied().flatten().ok_or(FeaError::NotCylindrical { face: face.clone(), item: "load", index: li, deviation: f64::INFINITY })?;
                let tris: Vec<Vec<Vec3>> = faces.loads[li].iter().map(|&t| a.face_coords(&a.faces[t].1)).collect();
                let (p0, p1) = bearing_coefficients(&tris, &c, total, s.tol).ok_or(FeaError::FaceSingular { load: li, face: face.clone() })?;
                for (k, &t) in faces.loads[li].iter().enumerate() {
                    let fnodes = &a.faces[t].1[..a.face_nodes];
                    let fe = face_traction_field(&tris[k], &|x, n| bearing_traction(&c, total, p0, p1, x, n))?;
                    add(&mut f, fnodes, &fe);
                }
            }
            Load::Remote { .. } | Load::Moment { .. } => {
                let (face, force, couple) = match *load {
                    Load::Remote { ref face, force, at } => {
                        if !(force.is_finite() && at.is_finite()) {
                            return Err(FeaError::NonFinite { what: "load", index: li });
                        }
                        (face, force, Err(at))
                    }
                    Load::Moment { ref face, moment } => {
                        if !moment.is_finite() {
                            return Err(FeaError::NonFinite { what: "load", index: li });
                        }
                        (face, Vec3::ZERO, Ok(moment))
                    }
                    _ => unreachable!(),
                };
                let tris: Vec<Vec<Vec3>> = faces.loads[li].iter().map(|&t| a.face_coords(&a.faces[t].1)).collect();
                let (lin, rot, c) = remote_traction(&tris, force, couple).ok_or(FeaError::FaceSingular { load: li, face: face.clone() })?;
                for (k, &t) in faces.loads[li].iter().enumerate() {
                    let fnodes = &a.faces[t].1[..a.face_nodes];
                    let fe = face_traction_field(&tris[k], &|x, _| lin + rot.cross(x - c))?;
                    add(&mut f, fnodes, &fe);
                }
            }
            Load::Gravity { g } => {
                if !g.is_finite() {
                    return Err(FeaError::NonFinite { what: "load", index: li });
                }
                let mut b = Vec::new();
                for (m, _) in s.materials() {
                    let rho = m.density()?;
                    recalled |= rho.recalled;
                    b.push(g * rho.value);
                }
                for e in 0..a.elements() {
                    let fe = body_force(a.order, &a.coords(e), b[s.body_of(e)], e, s.tol)?;
                    add(&mut f, a.cell(e), &fe);
                }
            }
            Load::Temperature { delta } => {
                if !delta.is_finite() {
                    return Err(FeaError::NonFinite { what: "load", index: li });
                }
                if s.loads.iter().position(|l| matches!(l, Load::Temperature { .. })) == Some(li) {
                    thermal_load(s, a, &mut f, &mut recalled)?;
                }
            }
        }
    }
    if s.heat.is_some() {
        thermal_load(s, a, &mut f, &mut recalled)?;
    }
    Ok((f, recalled))
}

/// FEA-THERMAL (SR1518): the thermal load of all that warms the study, added once.
fn thermal_load(s: &Study, a: &Active, f: &mut [f64], recalled: &mut bool) -> Result<(), FeaError> {
    let th = crate::thermal::Warm::each(s)?;
    *recalled |= th.iter().any(|w| w.recalled());
    let d = s.mats()?;
    for e in 0..a.elements() {
        let fe = crate::thermal::force(a.order, &a.coords(e), d.at(e), &th[s.body_of(e)], e, s.tol)?;
        for (k, &node) in a.cell(e).iter().enumerate() {
            for c in 0..3 {
                f[3 * node + c] += fe[3 * k + c];
            }
        }
    }
    Ok(())
}

/// FEA-KINDS (SR1492): the resolution every kind starts with, [`run_watched`]'s first steps in its order: the resolution
/// stage's bytes checked from the mesh's counts before they are allocated, the active view, the node frames, the
/// connectivity.
pub(crate) fn resolved<'a>(s: &Study<'a>) -> Result<(Active<'a>, support::Frames), FeaError> {
    let k = match s.order {
        Order::T10 => 10,
        Order::T4 => 4,
    };
    let nn = match s.order {
        Order::T10 => s.mesh.nodes.len(),
        Order::T4 => (s.mesh.corners as usize).min(s.mesh.nodes.len()),
    };
    let pre = s
        .mesh
        .tets
        .len()
        .saturating_mul(k)
        .saturating_mul(core::mem::size_of::<usize>())
        .saturating_add(s.mesh.boundary.len().saturating_mul(core::mem::size_of::<(Id, [usize; 6])>()))
        .saturating_add(nn.saturating_mul(support::NODE_FRAME_BYTES));
    if pre > s.budget {
        return Err(FeaError::TooLarge { elements: s.mesh.tets.len(), dofs: 3 * nn, bytes: pre, budget: s.budget });
    }
    let a = active(s)?;
    let frames = support::frames(s, &a)?;
    if s.contacts.is_none() {
        support::connected(&a)?;
    }
    Ok((a, frames))
}

/// Run the study: resolve, connectivity, rigid-mode check, D, loads, assembly, the constrained solve, the results and
/// the balance, in that order; the first refusal returns.
pub fn run(s: &Study) -> Result<StudyResult, FeaError> {
    run_watched(s, &mut |_| true)
}

/// FEAROUNDHOLE (LEDGER SR1407): [`run`] with `watch` asked at each stage's start, every 256th element of the assembly,
/// every 64th column of the envelope factor, every 1,024 rows of IC(0) and every PCG iteration, and twice in the
/// recovery; false stops the study: `FeaError::Stopped { stage }`, no result, every buffer dropped (no thread: the
/// caller's closure is the only seam). A watch that always continues is [`run`], bit for bit.
pub fn run_watched(s: &Study, watch: &mut dyn FnMut(Progress) -> bool) -> Result<StudyResult, FeaError> {
    run_with(s, watch, &result::results, |r| &mut r.cost)
}

/// What turns a solve into a result: the study, its view, frames, stiffnesses and load, the solve, whether a figure was
/// recalled, the bytes held, the watch.
pub(crate) type Finish<'f, R> =
    dyn Fn(&Study, &Active, &support::Frames, &Mats, &[f64], solve::Solved, bool, usize, &mut dyn FnMut(Progress) -> bool) -> Result<R, FeaError> + 'f;

/// FEA-MULTIMATERIAL (SR1586): THE road of a static study, [`run_watched`]'s whole, its last step `finish`'s: one body's
/// `result::results`, a bonded study's `bonded::results`. `cost` reaches the result's cost (the fallbacks are said there).
pub(crate) fn run_with<R>(
    s: &Study,
    watch: &mut dyn FnMut(Progress) -> bool,
    finish: &Finish<'_, R>,
    cost: fn(&mut R) -> &mut result::Cost,
) -> Result<R, FeaError> {
    // FEA-RESULT-BYTES (VUGFEASUPPORTS): the resolution stage's vectors (the active connectivity and faces, the node
    // frames) are checked against the budget BEFORE they are allocated, from the mesh's counts; once built, their exact
    // capacities (with the load lists, the fits, the prescribed values and the load vector) are the BASE every later
    // stage counts beside what it adds (crate::solve, crate::result).
    let (a, frames) = resolved(s)?;
    // With contacts each body is checked on its own, in every state (crate::contact).
    let modes = if s.contacts.is_none() { support::rigid_modes(&a, &frames, s.tol) } else { Vec::new() };
    if !modes.is_empty() {
        return Err(FeaError::Unconstrained { modes });
    }
    let d = s.mats()?;
    // NoLoad (VUGFEASUPPORTS): no load AND no prescribed motion. A study held at a moved face and loaded by nothing
    // else is legal: the motion is its load.
    // A press fit is a load too (SR1634).
    let moving = frames.moved.is_some() || s.contacts.is_some_and(|c| c.presses());
    if s.loads.is_empty() && !moving && s.heat.is_none() {
        return Err(FeaError::NoLoad);
    }
    let base = a.bytes().saturating_add(frames.bytes()).saturating_add(a.dofs().saturating_mul(core::mem::size_of::<f64>())).saturating_add(s.parts.map_or(0, |p| p.bytes)).saturating_add(s.heat.map_or(0, |h| h.bytes));
    if base > s.budget {
        return Err(FeaError::TooLarge { elements: a.elements(), dofs: a.dofs(), bytes: base, budget: s.budget });
    }
    let (f, rho_recalled) = loads(s, &a, &frames.faces)?;
    if f.iter().all(|&v| v == 0.0) && !moving {
        return Err(FeaError::NoLoad);
    }
    let recalled = d.recalled() || rho_recalled;
    let (first, road) = answer(s, &a, &frames, &d, &f, base, recalled, watch, finish, cost);
    match first {
        // FEA-SCALE SR1470 (C8): Auto's direct answer that misses the balance (the envelope's rounding on a thin part:
        // the 120 x 60 x 2 bending plate measured force_rel 5.5e-9) is no refused study: PCG answers, and says so.
        // Only when PCG cannot answer either does the person see the refusal, the envelope's own words.
        Err(first @ FeaError::Unbalanced { .. }) if s.road == Road::Auto && road == Some(Road::Envelope) => {
            let mut p = s.clone();
            p.road = Road::Pcg;
            match answer(&p, &a, &frames, &d, &f, base, recalled, watch, finish, cost).0 {
                Ok(mut r) => {
                    cost(&mut r).fell_back = true;
                    Ok(r)
                }
                Err(FeaError::Solve(_)) | Err(FeaError::Unbalanced { .. }) => Err(first),
                Err(e) => Err(e),
            }
        }
        other => other,
    }
}

/// One solve and its result, with FEA-BALANCE-PCG-MARGIN's re-solve (SR1472); beside it the road the solve took
/// (None when the solve itself refused).
#[allow(clippy::too_many_arguments)]
fn answer<R>(
    s: &Study,
    a: &Active,
    frames: &support::Frames,
    d: &Mats,
    f: &[f64],
    base: usize,
    recalled: bool,
    watch: &mut dyn FnMut(Progress) -> bool,
    finish: &Finish<'_, R>,
    cost: fn(&mut R) -> &mut result::Cost,
) -> (Result<R, FeaError>, Option<Road>) {
    let solved = match solve::solve(s, a, frames, d, f, base, watch) {
        Ok(v) => v,
        Err(e) => return (Err(e), None),
    };
    let road = solved.road;
    let pcg = road == Road::Pcg;
    let r = match finish(s, a, frames, d, f, solved, recalled, base, watch) {
        // FEA-BALANCE-PCG-MARGIN (SR1472): a PCG answer that missed the balance by rounding (within BALANCE_MARGIN of the
        // tolerance) is solved once more with the stop tightened by BALANCE_MARGIN; the first refusal stands when that
        // cannot answer. A miss past the margin is no rounding (a loose stop): refused at once, as before.
        Err(first @ FeaError::Unbalanced { force_rel, moment_rel, tolerance }) if pcg && force_rel.max(moment_rel) <= tolerance * BALANCE_MARGIN => {
            let mut tight = s.clone();
            tight.pcg_rel_tol = s.pcg_rel_tol / BALANCE_MARGIN;
            let solved = match solve::solve(&tight, a, frames, d, f, base, watch) {
                Ok(v) => v,
                Err(FeaError::Solve(geom_core::linalg::SolveRefusal::NotConverged { .. })) => return (Err(first), Some(road)),
                Err(e) => return (Err(e), Some(road)),
            };
            match finish(&tight, a, frames, d, f, solved, recalled, base, watch) {
                Ok(mut r) => {
                    cost(&mut r).rebalanced = true;
                    Ok(r)
                }
                Err(FeaError::Unbalanced { .. }) => Err(first),
                Err(e) => Err(e),
            }
        }
        other => other,
    };
    (r, Some(road))
}
