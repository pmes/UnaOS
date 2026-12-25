// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `fea_core` — the finite-element layer a Vug study runs on (VUGFEAELEMENT, LEDGER SR1330; plan arc A3).
//!
//! CHARTER: Vug — shared-core. Vug (`handlers/vug`, CODEX §2 3D, "CAD viewing, editing, and CAM/Slicing") owns CAD and
//! its materials analysis; this crate is the part both faces link through the face core (BP-handlers-4, BP-vug-4):
//! pure, f64 (BP-vug-1), its one geometric comparison taking the caller's `Tol` (BP-vug-2).
//!
//! * [`shape`]: the 4-node (T4) and 10-node (T10) tetrahedron in volume coordinates, T10 in the C3D10 node order
//!   (mid-edge nodes 4:(0,1) 5:(1,2) 6:(2,0) 7:(0,3) 8:(1,3) 9:(2,3)), the 3- and 6-node faces, the outward face tables.
//! * [`quad`]: the tetrahedron and triangle Gauss rules with their sources; each rule's degree is proven by the
//!   monomial tests (tests/quadrature.rs), and which rule integrates which integrand is argued by its degree there.
//! * [`element`]: the Jacobian, the strain-displacement matrix B in material_core's Voigt order [xx, yy, zz, yz, zx, xy]
//!   with ENGINEERING shear strain (tests/convention.rs proves it), the element stiffness Σ w Bᵀ D B det J mirrored to
//!   bitwise symmetry, the element volume and the Gauss-point strain and stress.
//! * [`load`]: consistent nodal loads: a body force (gravity = ρ g), a traction on a 3- or 6-node face, and a pressure
//!   that follows the (curved) face normal.
//! * [`assemble`]: D from material_core (rotated by a build orientation), and the element triplets into geom_core's
//!   `SymCsr` through `from_full_triplets`, node-major DOF (3 per node), under the caller's byte budget, with
//!   material_core's `recalled` carried to the assembled model.
//! * [`stress`]: von Mises and the principal stresses (geom_core's `jacobi_sym`).
//! * [`study`] (VUGFEASTATIC, LEDGER SR1333; plan arc A5): the linear static study on one solid body meshed by
//!   volmesh_core — supports and loads on the brep face `Name`s the mesh carries, the connectivity and rigid-mode
//!   checks before any solve ([`free_modes`]), the solve on both of geom_core's sparse roads chosen by the byte budget,
//!   the recovered nodal stress, von Mises, principal stresses, the factor of safety against material_core's design
//!   strength, the reactions and THE BALANCE CHECK ([`run`]).
//! * [`estimate`] (VUGFEAESTIMATE, LEDGER SR1335; plan arc A6, §3.3): every result carries an ESTIMATE of its error (an
//!   estimate, not a bound; FEAROUNDHOLE SR1410: the recovered and reported peaks' gap is a consistency measure, not a
//!   bound on the peak's mesh dependence) — the
//!   superconvergent patch recovery (Zienkiewicz-Zhu 1992) BESIDE the reported averaged field, the energy-norm error
//!   estimate per element and its relative global value; [`energy_error`] integrates a caller's field the same way (the
//!   tests' true error from a closed form). [`coarse`]: `MeshTooCoarse` flags read from the mesh alone. [`roller_edges`]:
//!   the singular-suspect roller edges (`on_support`). [`richardson`]: the same study on two or three meshes gives each
//!   reported quantity an error estimate, or says `OnSupport` / `Moved` where no bound exists, and `unconverged`.
//!
//! * [`cylinder`] and the supports of VUGFEASUPPORTS (LEDGER SR1349): a pin or bearing on a cylindrical face (`Support::
//!   Cylinder`, its axis and radius FITTED from the face's own nodes, `NotCylindrical` otherwise), a `Roller` on a plane
//!   OR a cylinder (the normal direction held), and PRESCRIBED displacement (`Moved`, `CylinderMoved`, `PointMoved`)
//!   through the same elimination, with the balance and the energy identity restated for it (`StudyResult::work`);
//!   loads through a pin (`Load::Bearing`, the cosine bearing pressure) and off the face (`Load::Remote`,
//!   `Load::Moment`, the least-squares traction), their resultants exact to rounding on any mesh ([`load`]).
//!
//! Every unsupported input is a named [`FeaError`], never a wrong number and never a panic.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod assemble;
pub mod element;
pub mod load;
pub mod quad;
pub mod shape;
pub mod stress;
pub mod study;
pub mod estimate;
pub mod richardson;
pub mod bonded; // FEA-MULTIMATERIAL (SR1586)
pub mod contact; // FEA-CONTACT (SR1634)
pub mod settled; // SAFETY-OTHER-CORNER (SR1589)
pub mod coarse;
pub mod cylinder;
pub mod peak;
pub mod kinds;
pub mod reaction; // FEA-REACTIONS (SR1517)
pub mod thermal; // FEA-THERMAL (SR1518)
pub mod heat; // FEA-CONDUCTION (SR1736)
mod grip; // FEA-GRIP (SR1735)
pub mod fatigue; // FEA-FATIGUE (SR1731)
pub mod root; // FEA-THREAD (SR1902)

mod result;
mod solve;
mod support;

use alloc::string::String;
use core::fmt;

pub use assemble::{Assembled, assemble, constitutive};
pub use element::{BMatrix, ElementMatrix, GaussStress, b_matrix, gauss_stress, is_straight, jacobian, stiffness, volume};
pub use load::{BearingPressure, bearing_pressure, body_force, face_pressure, face_traction, face_traction_field};
pub use quad::Rule;
pub use shape::{Order, Shape, T4_FACES, T10_EDGES, T10_FACES, face_shape, shape};
pub use stress::{Principal, principal, von_mises};
pub use study::{
    BALANCE_MARGIN, BALANCE_REL, LINEAR_DISPLACEMENT, SA_MAX_ITER, WORK_SECONDS, LINEAR_STRAIN, Load, MIN_ACROSS, MIN_PER_QUARTER, PCG_REL_TOL, ROLLER_EDGE_DEG, Road,
    Study, Support, free_modes, roller_edges, run,
};
pub use study::{Progress, Stage, run_watched}; // FEAROUNDHOLE (SR1407)
pub use kinds::{Buckle, Buckling, Kind, MODES_MAX, Modal, Mode, run_buckling_watched, run_modal_watched}; // FEA-KINDS (SR1492, SR1493)
pub use heat::{Heat, Temperatures, Temps, temperatures}; // FEA-CONDUCTION (SR1736)
pub use fatigue::{Beside, Cycle, End, Fatigue, Life, beside, fatigue, swinging, swinging_bodies}; // FEA-FATIGUE (SR1731, SR1761)
pub use solve::{CONTACT_FLOPS, ENVELOPE_FLOPS, IC0_SHIFTS}; // FEAROUNDHOLE (SR1407)
pub use result::{
    Balance, Cost, Criterion, FloorStop, floor_words, parts, ErrorEstimate, Exceeds, OutsideLinear, Peak, PinReaction, Reaction, Safety, StudyResult, Tripped,
    Work, Worst,
};
pub use estimate::{Patches, compliance, energy_error};
pub use richardson::{Extrapolated, Level, MIN_RATIO, Richardson, UNCONVERGED, extrapolate, richardson};
pub use settled::{Settled, settle}; // SAFETY-OTHER-CORNER (SR1589)
pub use coarse::{Measure, MeshTooCoarse, coarse};
pub use support::{FreeMode, RollerEdge};
pub use cylinder::{Cylinder, cylinder};
pub use peak::{
    Check, Companion, GROWS_P, INSIDE_CORNER_DEG, InsideEdge, PeakTrust, Singular, THIN_EDGE_DEG, Unchecked, grows, inside_edges, outside_edges, thin_edge, observed_rate, patch_gap, peak_trust,
    singular_static,
}; // FEA-PEAK-ESTIMATE (SR1421)
pub use volmesh_core::{Id, Name, NameRefusal, Ref, RefKind, VolMesh}; // VUGSTUDYNAMES (SR1364): Ref, the one face name

pub use geom_core::linalg::{Precond, SolveRefusal};
use geom_core::Vec3;
pub use material_core::MaterialError;

/// Why an element, a load or an assembly cannot be answered: the named refusal every fn returns.
#[derive(Clone, Debug, PartialEq)]
pub enum FeaError {
    /// det J is not positive (or not finite) at quadrature point `point` of element `element`: the element is inverted,
    /// flat, or so curved that its map folds.
    ElementInverted { element: usize, point: usize, det_j: f64 },
    /// material_core's refusal, passed through whole (a material lacking Poisson's ratio arrives as `MaterialField`).
    Material(MaterialError),
    /// geom_core's refusal, passed through from assembly (`TooLarge`, `Asymmetric`, ...).
    Solve(SolveRefusal),
    /// Slot `slot` of element `element` names node `node`, past the `nodes` coordinates given.
    NodeOutOfRange { element: usize, slot: usize, node: usize, nodes: usize },
    /// A value that is not finite: `what` is "node" (a coordinate), "load" or "displacement", `index` the entry.
    NonFinite { what: &'static str, index: usize },
    /// Element `element` names node `node` twice.
    RepeatedNode { element: usize, node: usize },
    /// A flat connectivity of `len` entries is not a whole number of `stride`-node elements.
    Connectivity { len: usize, stride: usize },
    /// A count that does not match: `what` is "nodes", "face nodes" or "displacement".
    Dimension { what: &'static str, expected: usize, got: usize },
    /// The study's elements form `pieces` > 1 separate bodies (no shared node joins them): a piece the supports do not
    /// reach would be free while the rigid-mode check, which reads only the supports, says held. Refused before it.
    Disconnected { pieces: usize },
    /// The supports leave the body free to move: each [`FreeMode`] names a rigid motion in words. Checked before any
    /// assembly, never left to a zero pivot.
    Unconstrained { modes: alloc::vec::Vec<FreeMode> },
    /// The reactions do not balance the applied loads: |F + R| / Σ |f_i| = `force_rel` or the moment's `moment_rel` exceeds
    /// the study's `tolerance`. The balance sees only the RIGID-BODY PROJECTION of the solve's residual (the sum of the
    /// free residual and its moment): a residual that is self-equilibrated passes it, so it does not prove the field
    /// accurate; `Cost::residual` is the true relative residual that bounds the rest.
    Unbalanced { force_rel: f64, moment_rel: f64, tolerance: f64 },
    /// A support or a load (`item`, its index in the study) names a face the mesh's body does not resolve to one face
    /// carrying boundary triangles. VUGSTUDYNAMES (SR1364): `face` is the durable word as given, `why` brep_core's own
    /// refusal (`SourceGone` naming the gone source, `NoSuch`, `WrongKind`).
    NoSuchFace { face: Ref, item: &'static str, index: usize, why: NameRefusal },
    /// VUGSTUDYNAMES (SR1364): a support or a load names `count` faces of the mesh's body (a face a boolean split, or an
    /// index word two operands share): none is picked.
    AmbiguousFace { face: Ref, item: &'static str, index: usize, count: u32 },
    /// Load `load` (a force or pressure) is on a face support `support` holds: the load would go straight into the
    /// reaction.
    LoadOnSupport { load: usize, support: usize, face: Ref },
    /// Roller `support` is on a face that is NEITHER planar NOR cylindrical: a node lies `deviation` mm off the plane of
    /// its first triangle, past `Tol.lin`, and no cylinder fits its nodes within `Tol.lin` (a cone, a sphere, a torus).
    /// A roller on a cylinder holds the radial direction (VUGFEASUPPORTS).
    RollerNotPlanar { support: usize, face: Ref, deviation: f64 },
    /// A support or a load (`item` "support", "load" or "face", `index` its place in the study) needs a cylindrical face
    /// and `name` is not one: `deviation` is the largest distance (mm) of a face node from the best-fit cylinder, past
    /// `Tol.lin`, or infinity for a planar face (a plane's fit runs off to an infinite radius).
    NotCylindrical { face: Ref, item: &'static str, index: usize, deviation: f64 },
    /// Supports `other` (first) and `support` prescribe different displacements at node `node`: along a direction both
    /// hold they differ by `gap` mm, past `Tol.lin` (a moved face sharing nodes with a fixed one).
    SupportsConflict { node: usize, support: usize, other: usize, gap: f64 },
    /// Moved cylinder `support`'s displacement is not along its fitted axis: `angle` radians off it, past `Tol.ang`.
    MovedOffAxis { support: usize, angle: f64 },
    /// Moved point `support` has a non-zero displacement on axis `axis` (0 x, 1 y, 2 z), which it does not hold.
    MovedFree { support: usize, axis: usize },
    /// Bearing `load` on `name` pushes along the fitted axis by `axial` N, past `Tol.ang` x |F|: a pin carries an axial
    /// force through a shoulder, a collar, a nut or friction, never by the hole wall's bearing pressure, so it is refused
    /// rather than invented as a wall shear (put the axial part on the shoulder face as a Force).
    BearingAlongAxis { load: usize, face: Ref, axial: f64 },
    /// The traction load `load` on `name` cannot be built: a Bearing whose face has no area facing the force (the
    /// half of the wall it would press is not part of the face), or a Remote / Moment face whose area second-moment
    /// tensor is not positive definite (a face of no area).
    FaceSingular { load: usize, face: Ref },
    /// Point support `support` names a point no mesh node lies within `Tol.lin` of.
    NoSuchNode { support: usize, at: Vec3 },
    /// The study has no load, or every load assembles to zero.
    NoLoad,
    /// The study needs `bytes` (assembly, the constrained system or the solve road) past the caller's `budget`, for
    /// `elements` elements and `dofs` DOF; checked before the allocation (geom_core's `TooLarge`, with the counts).
    TooLarge { elements: usize, dofs: usize, bytes: usize, budget: usize },
    /// No patch around vertex `node` (three rings grown, full degree and degree 1) gave a well-conditioned fit: the
    /// recovered stress there cannot be formed.
    Recovery { node: usize },
    /// Two Richardson levels differ in `what`: "material", "order", "build", "process", "supports", "loads" or "heat".
    NotSameStudy { what: &'static str },
    /// A Richardson level is refined by `ratio` (h_coarse / h_fine from the meshes), below `richardson::MIN_RATIO`.
    NotRefined { ratio: f64 },
    /// FEAROUNDHOLE (LEDGER SR1407): the caller's watch ([`run_watched`]) answered false during `stage`. No result and
    /// nothing held: every buffer of the study was dropped on the way out.
    Stopped { stage: Stage },
    /// FEA-KINDS (SR1492): a study asked for `asked` modes, outside 1..=`max` ([`kinds::MODES_MAX`]).
    Modes { asked: usize, max: usize },
    /// FEA-KINDS (SR1492): the part has `free` free degrees of freedom, fewer than the `asked` modes.
    TooFewFree { free: usize, asked: usize },
    /// FEA-KINDS (SR1492, K3): the eigen search did not settle in `iterations` steps (its worst backward error `worst`):
    /// no frequency or factor of the unsettled block is given.
    EigenNotSettled { iterations: usize, worst: f64 },
    /// FEA-THERMAL (SR1518): a temperature load in a frequency or buckling study (`kind` names it): not modelled there.
    TemperatureInKind { kind: &'static str },
    /// FEA-CONDUCTION (SR1736): no face is held at a temperature and none loses heat to air.
    HeatLoose,
    /// FEA-CONDUCTION (SR1736): `heat` (its index) loses heat to air at a rate that is not over zero.
    HeatFilm { heat: usize },
    /// FEA-CONDUCTION (SR1736): `heat` and `other` (first) hold two faces that meet at different temperatures.
    HeatConflict { heat: usize, other: usize },
    /// FEA-CONDUCTION (SR1736): `heat` and `other` (first) are on one face and one of them holds its temperature.
    HeatOnHeld { heat: usize, other: usize },
    /// FEA-CONDUCTION (SR1736): heat through a material whose strength has a direction (a printed part, `id`).
    HeatPrinted { id: String },
    /// FEA-CONDUCTION (SR1736): a study warmed by a [`heat`] and by a [`Load::Temperature`].
    HeatAndTemperature,
    /// FEA-CONDUCTION (SR1736): heat in a study whose bodies touch without being glued.
    /// FEA-WARMING (SR1800): a time is asked of a study with no heat.
    TimeWithoutHeat,
    /// FEA-WARMING (SR1800): the slowest place settles at `settles` and never passes `to` (K).
    NeverReaches { to: f64, settles: f64 },
    /// HEAT-REST (SR1797): two heats of one kind are on one face (or on the rest of one body).
    HeatTwice { heat: usize, other: usize },
    /// HEAT-REST (SR1797): a heat on the rest of the faces finds none left.
    HeatRestNone { heat: usize },
    /// HEAT-JOINT (SR1798): `body` touches the others without glue, and nothing says how hot it is.
    HeatLooseBody { body: usize },
    /// FEA-CONDUCTION (SR1736): the watts in and out differ by `apart`, over the `allowed`.
    HeatUnbalanced { into: f64, out: f64, apart: f64, allowed: f64 },
    /// FEA-FATIGUE (SR1761): every load of a study that swings is said to stand.
    NothingSwings,
    /// FEA-FATIGUE (SR1731): a swinging load on a material whose strength has a direction (a printed part, `id`).
    CyclePrinted { id: String },
    /// FEA-BONDED-KINDS (SR1704): a frequency or buckling study whose bodies touch without being glued.
    ContactInKind { kind: &'static str },
    /// FEA-MULTIMATERIAL (SR1586): support or load `index` (`item`) is on a face glued to body `to` of a bonded study: it
    /// is inside the assembly, so nothing outside can hold or push it.
    GluedFace { face: Ref, item: &'static str, index: usize, to: usize },
    /// FEA-MULTIMATERIAL (SR1586): the bodies handed to a bonded study do not make one mesh at body `body`: `what`.
    BondNodes { body: usize, what: &'static str },
    /// FEA-CONTACT (SR1634): the contact between `bodies` cannot be made: `what`.
    Contact { bodies: [usize; 2], what: &'static str },
    /// FEA-CONTACT (SR1634): `body` is free to move as `modes` say though every contact is closed.
    ContactLoose { body: usize, modes: alloc::vec::Vec<FreeMode> },
    /// FEA-CONTACT (SR1634): the loads pull `body` off everything that could hold it.
    ContactLifts { body: usize },
    /// FEA-CONTACT (SR1634): after `passes` solves `flips` corners of the contact faces still change between open and closed.
    ContactNotSettled { passes: usize, flips: usize },
    /// FEA-COULOMB (SR1795): a friction coefficient of `mu` does not hold `bodies`: the whole face slides. `by`: how much more is asked of
    /// it than it has, a share of what it has, where that was read (SR1796).
    ContactSlips { bodies: [usize; 2], mu: f64, by: Option<f64> },
    /// FEA-COULOMB (SR1795): after `passes` solves friction on the contact between `bodies` still changes.
    FrictionNotSettled { bodies: [usize; 2], mu: f64, passes: usize },
    /// FEA-CONTACT (SR1634): the faces of `bodies` slide `by` mm over each other, past [`contact::MOST_SLIDE`] of the narrowest
    /// shared face's `width`.
    ContactSlid { bodies: [usize; 2], by: f64, width: f64 },
    /// FEA-BOLT (SR1840): `body` cannot be tightened as a bolt: `what`.
    Bolt { body: usize, what: &'static str },
    /// FEA-BOLT (SR1840): bolt `body` was to pull with `asked` N and no shortening gives it; `got` at the last try.
    BoltNotReached { body: usize, asked: f64, got: f64 },
    /// FEA-BOLT (SR1840): nothing is put on in `step` of `last`.
    StepEmpty { step: usize, last: usize },
    /// FEA-BOLT (SR1840): steps in a study none of whose bodies are in contact.
    StepsWithoutContact,
    /// FEA-JOINT-HEAT (SR1904): after `turns` turns the temperatures still moved by `warmth` of their range and the pressures by `press` of the highest.
    HeatTurns { turns: usize, warmth: f64, press: f64 },
    /// FEA-JOINT-HEAT (SR1904): the heat across this contact follows what presses it, and nothing says what does: heat alone, or heat over time.
    HeatNotPressed { bodies: [usize; 2] },
    /// FEA-GRIPS-UNLIKE (SR1909): the two grip whatever it takes, and warmed they grow by different amounts.
    GripsUnlike { bodies: [usize; 2] },
    /// FEA-BOLT-HEAT (SR1905): heat that goes on changing, in a study with a bolt or steps.
    HeatInSteps,
    /// FEA-BOLT-HEAT (SR1905): the step that swings is the one the warmth goes on in.
    HeatSwings,
    /// FEA-BOLT (SR1840): the contact faces have `corners` corners, over the `most` a joint is reduced to.
    JointTooLarge { corners: usize, most: usize },
    /// FEA-BOLT (SR1840): step `step` still changed after `sweeps` sweeps.
    JointNotSettled { step: usize, sweeps: usize },
    /// FEA-BOLT (SR1840): the answer, read on itself, is off the contact's law by `off` of the largest corner force.
    JointOffLaw { off: f64 },
    /// FEA-BOLT (SR1842): after `rounds` rounds a swing's ends still move, by `off` of the swing; FEA-WALK (SR1901): or two bodies still slide on
    /// over each other, by so many mm in the last round; `steady`: as much as in the rounds before it; `by`: the share that
    /// figure still moves by when the load's way is gone through more finely (0: under 1 %). FEA-CREEP (SR1910): `stroke` how far (mm) the same
    /// faces go to and fro each time.
    SwingNotSettled { rounds: usize, off: f64, on: Option<([usize; 2], f64)>, steady: bool, by: f64, stroke: f64 },
    /// FEA-WALK (SR1901): with its strokes in `parts` a swing's outcome is still `by` (a share) off the one with half as many; infinite: one comes
    /// to rest and the other does not.
    SwingPartsTell { parts: usize, by: f64 },
}

impl From<MaterialError> for FeaError {
    fn from(e: MaterialError) -> Self {
        FeaError::Material(e)
    }
}

impl From<SolveRefusal> for FeaError {
    fn from(e: SolveRefusal) -> Self {
        FeaError::Solve(e)
    }
}

impl FeaError {
    /// FEA-CONTACT (SR1634): a contact's refusal with each body by `name` (THE sentence; Display numbers them); None for every
    /// other refusal.
    pub fn contact_words(&self, name: &dyn Fn(usize) -> String) -> Option<String> {
        use alloc::format;
        Some(match self {
            FeaError::Contact { bodies: [a, b], what } => format!("Contact: between {} and {}: {what}", name(*a), name(*b)),
            FeaError::ContactLoose { body, modes } => {
                let how: alloc::vec::Vec<String> = modes.iter().map(|m| format!("{m}")).collect();
                format!("ContactLoose: {} is not held: {}; a face that slides holds only straight across itself, so add a support that stops it", name(*body), how.join("; "))
            }
            FeaError::ContactLifts { body } => {
                format!("ContactLifts: the loads pull {} off the faces it rests on and nothing else holds it; add a support, or turn the load", name(*body))
            }
            FeaError::ContactSlips { bodies: [a, b], mu, by: Some(by) } => format!(
                "ContactSlips: a friction coefficient of {mu} does not hold {} and {} together: these loads ask {} than it has where the faces press; press them harder, load them less, or add a support that stops it",
                name(*a),
                name(*b),
                match by {
                    by if *by <= 1.0 => format!("about {:.2} % more of it", 100.0 * by),
                    by if *by < 100.0 => format!("about {:.1} times more of it", by),
                    _ => String::from("a hundred times more of it, and over,"),
                }
            ),
            FeaError::ContactSlips { bodies: [a, b], mu, by: None } => format!(
                "ContactSlips: a friction coefficient of {mu} does not hold {} and {} together: under these loads the whole face slides; press them harder, load them less, or add a support that stops it",
                name(*a),
                name(*b)
            ),
            FeaError::FrictionNotSettled { bodies: [a, b], mu, passes } => format!(
                "FrictionNotSettled: after {passes} solves the friction between {} and {} (coefficient {mu}) still changes, as it does very near the load they slip at; no answer is given; load them a little less, or press them a little harder",
                name(*a),
                name(*b)
            ),
            FeaError::ContactSlid { bodies: [a, b], by, width } => format!(
                "ContactSlid: {} and {} slide {by:.3} mm over each other, more than {:.0} % of the {width:.3} mm their narrowest shared face is wide; this study is for faces that stay about where they are drawn",
                name(*a),
                name(*b),
                100.0 * contact::MOST_SLIDE
            ),
            FeaError::ContactNotSettled { passes, flips } => format!(
                "ContactNotSettled: after {passes} solves {flips} places on the contact faces still change between pressed and open; no answer is given (a finer mesh there, or a support that holds the loose body, can help)"
            ),
            FeaError::Bolt { body, what } => format!("Bolt: {}: {what}", name(*body)),
            FeaError::BoltNotReached { body, asked, got } => format!(
                "BoltNotReached: {} cannot be tightened to {asked} N: however far it is drawn up it pulls with {:.1} N; see that its head and its nut each press on what it clamps, and that nothing else keeps them apart",
                name(*body),
                got.abs()
            ),
            FeaError::StepEmpty { step: 0, .. } => String::from("StepEmpty: steps are counted from 1; give step=1 or a higher whole number"),
            FeaError::StepEmpty { step, last } => format!("StepEmpty: nothing is put on in step {step} of {last}; number the steps 1, 2, 3 with none left out"),
            FeaError::HeatTurns { turns, warmth, press } => format!(
                "HeatTurns: after {turns} turns of working out the temperatures by what presses the joint and what presses it by the temperatures they still do not agree: the last moved a temperature by {:.2} % of their range and a pressure by {:.2} % of the highest. Such a joint can have no state it settles in; press it harder, or give its conductance without at=",
                100.0 * warmth, 100.0 * press
            ),
            FeaError::HeatNotPressed { bodies: [a, b] } => format!(
                "HeatNotPressed: the heat from {} to {} is said to follow what presses them (at=), and nothing here works that out: the study has heat alone, or reads it over time (time=, reach=); give it supports and loads and let the heat settle, or take at= out",
                name(*a), name(*b)
            ),
            FeaError::GripsUnlike { bodies: [a, b] } => format!(
                "GripsUnlike: {} and {} grip each other whatever it takes, and warmed they grow by different amounts. No real pair of faces holds that: the joint would read as pressed when it has come loose. Give it the friction the two faces have (mu=; dry steel on steel is often put at 0.15, for an example, not a figure for yours), or let them slide (kind=slide); if they are one piece, take the contact out and they are glued",
                name(*a), name(*b)
            ),
            FeaError::StepsWithoutContact => String::from(
                "StepsWithoutContact: a bolt or an order of loads needs two parts that touch: where everything is glued the order makes no difference; add a contact, or take the preload and the steps out",
            ),
            FeaError::HeatInSteps => String::from("HeatInSteps: heat over time (time=, reach=) beside a bolt or steps is not worked out: what presses the joint would change with it all the way; take time= or reach= out, and the heat goes on in a step as it settles"),
            FeaError::HeatSwings => String::from("HeatSwings: the last step swings, and it is the one the heat or the temperature goes on in: a part does not warm and cool as fast as a load comes and goes; give the loads that swing a later step= than the heat"),
            FeaError::JointTooLarge { corners, most } => {
                format!("JointTooLarge: the contact faces have {corners} corners, over the {most} a joint in steps is worked out on; make the mesh coarser there, or put fewer bolts in one study")
            }
            FeaError::JointNotSettled { step, sweeps } => format!(
                "JointNotSettled: in step {step} the contact faces still change after {sweeps} sweeps, as they do close to the load they slip at, or past it; no answer is given; load them a little less, or tighten a little more"
            ),
            FeaError::JointOffLaw { off } => format!("JointOffLaw: the answer breaks the contact's own rule by {off:.1e} of its largest force, so it is not given; it happens where one part is some thousand million times as stiff as the one it touches: give a part that stands for a rigid one a hundred thousand times the other's stiffness, no more. Else a finer mesh at the contact can help"),
            FeaError::SwingNotSettled { rounds, on: Some((b, mm)), steady: true, by, stroke, .. } => format!(
                "SwingNotSettled: the joint works itself loose: each time the load comes and goes {} slides on over {}, by {} mm{}, the same in round {rounds} as in the rounds before it, and it does not stop. Tighten it more, let the load swing less, or stop it with a shoulder or a pin; a push along the face that stands all the time makes it worse{}",
                name(b[1]), name(b[0]), kinds::sig4(*mm), if *by > 0.0 { " or so" } else { "" },
                if *mm < 0.1 * stroke {
                    format!(". It goes to and fro by {} mm each time: where nothing pushes it along, a coarse mesh alone can make so small a part of that; halve the element size and see whether it falls", kinds::sig4(*stroke))
                } else {
                    String::new()
                }
            ),
            FeaError::SwingNotSettled { rounds, on: Some((b, by)), .. } => format!(
                "SwingNotSettled: after {rounds} rounds of the swinging load the joint has not come to rest: {} still slides on over {}, by {} mm in the last; it may be working itself loose; tighten it more, or let the load swing less",
                name(b[1]), name(b[0]), kinds::sig4(*by)
            ),
            FeaError::SwingNotSettled { rounds, off, .. } => format!(
                "SwingNotSettled: after {rounds} rounds of the swinging load the joint still creeps, by {:.1} % of the swing from one round to the next; it may be working itself loose; tighten it more, or let the load swing less",
                100.0 * off
            ),
            FeaError::SwingPartsTell { parts, by } => match by.is_finite() {
                true => format!("SwingPartsTell: what the joint comes to under its swinging load still changes by {:.1} % when the load's way is gone through in {parts} steps instead of half as many, so no answer is given; tighten it more, or let the load swing less, so that fewer places lift and land", 100.0 * by),
                false => format!("SwingPartsTell: whether the joint comes to rest or works itself loose still depends on how finely the load's way is gone through ({parts} steps at the most), so no answer is given; tighten it more, or let the load swing less"),
            },
            _ => return None,
        })
    }
}

impl fmt::Display for FeaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FeaError::ElementInverted { element, point, det_j } => {
                write!(f, "ElementInverted: element {} has det J = {} at quadrature point {}", element, det_j, point)
            }
            FeaError::Material(e) => write!(f, "{}", e),
            FeaError::Solve(SolveRefusal::IcBreakdown { pivot, value }) => write!(
                f,
                "Solve: IcBreakdown: the incomplete Cholesky preconditioner met the pivot {} at row {} (it can on a sound body); set the study's preconditioner to Jacobi3",
                value, pivot
            ),
            FeaError::Stopped { stage } => write!(f, "Stopped: the study was stopped while {}; it holds no result", stage.words()),
            FeaError::Modes { asked, max } => write!(f, "Modes: {asked} modes asked; a study takes 1 to {max}"),
            FeaError::TooFewFree { free, asked } => write!(f, "TooFewFree: the part has {free} free degrees of freedom, fewer than the {asked} modes asked"),
            FeaError::EigenNotSettled { iterations, worst } => write!(
                f,
                "EigenNotSettled: the search did not settle in {iterations} steps (its worst residual {worst:.0e}): no frequency or factor is given"
            ),
            FeaError::ContactInKind { kind } => write!(
                f,
                "ContactInKind: {kind} takes bodies that are glued, not a contact: how much of a contact is pressed changes with the load, so there is no one stiffness"
            ),
            FeaError::CyclePrinted { id } => write!(
                f,
                "CyclePrinted: {id} is weaker across its layers than along them, and this library holds no figure for how such a part lasts under a swinging load"
            ),
            FeaError::NothingSwings => f.write_str("NothingSwings: the study swings its loads (cycle=) and every one of them stands (swing=no): let one swing, or take cycle= out"),
            FeaError::HeatLoose => f.write_str(
                "HeatLoose: nothing says how hot the part is: keep a face at a temperature (held=), or let one lose heat to air (film= air=)"
            ),
            FeaError::HeatFilm { heat } => write!(f, "HeatFilm: heat {heat}: how much heat a face loses to air (film=) is over zero"),
            FeaError::HeatConflict { heat, other } => write!(
                f,
                "HeatConflict: heat {heat} and heat {other} keep two faces that meet at different temperatures, and their shared edge cannot be both"
            ),
            FeaError::HeatOnHeld { heat, other } => write!(
                f,
                "HeatOnHeld: heat {heat} and heat {other} are on one face; a face kept at a temperature takes what heat that needs, so keep one of the two"
            ),
            FeaError::HeatPrinted { id } => write!(
                f,
                "HeatPrinted: {id} is not the same across its layers as along them, and this library holds no figure for how such a part conducts heat"
            ),
            FeaError::HeatAndTemperature => f.write_str("HeatAndTemperature: the study has heat and a temperature load: both say how hot the part is; take one of the two out"),
            FeaError::HeatTwice { heat, other } => write!(f, "HeatTwice: heat {other} and heat {heat} say the same kind of thing of one face, which would count it twice; keep one of the two"),
            FeaError::TimeWithoutHeat => f.write_str("TimeWithoutHeat: the study has time= or reach= and no heat, so nothing of it changes with time; add a heat, or take time= out"),
            FeaError::NeverReaches { to, settles } => write!(f, "NeverReaches: not every place ever passes {to} K: the slowest settles at {} K; ask for less, or give the part more heat", kinds::sig4(*settles)),
            FeaError::HeatRestNone { heat } => write!(f, "HeatRestNone: heat {heat} is on the rest of the faces, and the other heats name every one of them; take it out"),
            FeaError::HeatLooseBody { body } => write!(f, "HeatLooseBody: {}", heat::loose_words(&alloc::format!("body {}", body + 1))),
            FeaError::HeatUnbalanced { into, out, apart, allowed } => write!(
                f,
                "HeatUnbalanced: {into:.6} W go in and {out:.6} W come out, apart by {apart:.1e} W, over the {allowed:.1e} W allowed: no temperature is given"
            ),
            FeaError::TemperatureInKind { kind } => write!(
                f,
                "TemperatureInKind: a temperature does not enter {kind} here; it is a load of a stress study only"
            ),
            FeaError::GluedFace { face, item, index, to } => write!(
                f,
                "GluedFace: {item} {index} is on {}, which is glued to body {}: it is inside the assembly, so nothing outside can hold or push it",
                face.to_word(),
                to + 1
            ),
            FeaError::Contact { .. }
            | FeaError::ContactLoose { .. }
            | FeaError::ContactLifts { .. }
            | FeaError::ContactSlid { .. }
            | FeaError::ContactSlips { .. }
            | FeaError::FrictionNotSettled { .. }
            | FeaError::Bolt { .. }
            | FeaError::BoltNotReached { .. }
            | FeaError::StepEmpty { .. }
            | FeaError::StepsWithoutContact
            | FeaError::HeatInSteps
            | FeaError::HeatSwings
            | FeaError::HeatTurns { .. }
            | FeaError::HeatNotPressed { .. }
            | FeaError::GripsUnlike { .. }
            | FeaError::JointTooLarge { .. }
            | FeaError::JointNotSettled { .. }
            | FeaError::JointOffLaw { .. }
            | FeaError::SwingNotSettled { .. }
            | FeaError::SwingPartsTell { .. }
            | FeaError::ContactNotSettled { .. } => f.write_str(&self.contact_words(&|b| alloc::format!("body {}", b + 1)).unwrap_or_default()),
            FeaError::BondNodes { body, what } => write!(f, "BondNodes: body {}: {what}", body + 1),
            FeaError::Solve(e) => write!(f, "Solve: {:?}", e),
            FeaError::NodeOutOfRange { element, slot, node, nodes } => {
                write!(f, "NodeOutOfRange: element {} slot {} names node {} of {}", element, slot, node, nodes)
            }
            FeaError::NonFinite { what, index } => write!(f, "NonFinite: {} {}", what, index),
            FeaError::RepeatedNode { element, node } => write!(f, "RepeatedNode: element {} names node {} twice", element, node),
            FeaError::Connectivity { len, stride } => {
                write!(f, "Connectivity: {} entries is not a whole number of {}-node elements", len, stride)
            }
            FeaError::Dimension { what, expected, got } => {
                write!(f, "Dimension: {} expected {}, got {}", what, expected, got)
            }
            FeaError::Disconnected { pieces } => {
                write!(f, "Disconnected: the mesh is {} separate pieces; a study is one connected body", pieces)
            }
            FeaError::Unconstrained { modes } => {
                write!(f, "Unconstrained: the supports leave {} rigid motion(s) free:", modes.iter().map(|m| m.count()).sum::<usize>())?;
                for (i, m) in modes.iter().enumerate() {
                    write!(f, "{} {}", if i == 0 { "" } else { ";" }, m)?;
                }
                Ok(())
            }
            FeaError::Unbalanced { force_rel, moment_rel, tolerance } => write!(
                f,
                "Unbalanced: reactions miss the applied loads by {:e} (force) and {:e} (moment), relative, past {:e}",
                force_rel, moment_rel, tolerance
            ),
            FeaError::NoSuchFace { face, item, index, why } => write!(
                f,
                "NoSuchFace: {} {} names the face {}, which the body does not resolve: {}",
                item,
                index,
                face.to_word(),
                volmesh_core::why_words(why)
            ),
            FeaError::AmbiguousFace { face, item, index, count } => write!(
                f,
                "AmbiguousFace: {} {} names the face {}, which is {} faces of the body; name one of them by its source word",
                item,
                index,
                face.to_word(),
                count
            ),
            FeaError::LoadOnSupport { load, support, face } => {
                write!(f, "LoadOnSupport: load {} is on {}, held by support {}", load, face.to_word(), support)
            }
            FeaError::RollerNotPlanar { support, face, deviation } => write!(
                f,
                "RollerNotPlanar: roller {} on {}: a node lies {} mm off the face's plane",
                support,
                face.to_word(),
                deviation
            ),
            FeaError::NotCylindrical { face, item, index, deviation } => write!(
                f,
                "NotCylindrical: {} {} names {}, which is not a cylinder: {}",
                item,
                index,
                face.to_word(),
                if deviation.is_finite() {
                    alloc::format!("a node lies {:e} mm off the best-fit cylinder", deviation)
                } else {
                    String::from("the face is planar")
                }
            ),
            FeaError::SupportsConflict { node, support, other, gap } => write!(
                f,
                "SupportsConflict: supports {} and {} hold node {} to displacements {:e} mm apart",
                other, support, node, gap
            ),
            FeaError::MovedOffAxis { support, angle } => {
                write!(f, "MovedOffAxis: moved cylinder {} is moved {:e} rad off its axis", support, angle)
            }
            FeaError::MovedFree { support, axis } => write!(
                f,
                "MovedFree: moved point {} moves along {}, which it does not hold",
                support,
                ["x", "y", "z"][(*axis).min(2)]
            ),
            FeaError::BearingAlongAxis { load, face, axial } => write!(
                f,
                "BearingAlongAxis: bearing {} on {} pushes {} N along the pin's axis; put that part on the shoulder face as a force",
                load,
                face.to_word(),
                axial
            ),
            FeaError::FaceSingular { load, face } => write!(
                f,
                "FaceSingular: load {} on {} cannot be carried by that face (no area faces it)",
                load,
                face.to_word()
            ),
            FeaError::NoSuchNode { support, at } => {
                write!(f, "NoSuchNode: point support {} at ({}, {}, {}) is on no mesh node", support, at.x, at.y, at.z)
            }
            FeaError::NoLoad => write!(f, "NoLoad: the study has no load"),
            FeaError::TooLarge { elements, dofs, bytes, budget } => write!(
                f,
                "TooLarge: {} elements, {} DOF need {} bytes, past the budget of {}",
                elements, dofs, bytes, budget
            ),
            FeaError::Recovery { node } => {
                write!(f, "Recovery: no well-conditioned stress patch around vertex {} after three rings", node)
            }
            FeaError::NotSameStudy { what } => write!(f, "NotSameStudy: the two levels differ in {}", what),
            FeaError::NotRefined { ratio } => write!(
                f,
                "NotRefined: the levels' element sizes differ by {} (h_coarse / h_fine), below {}",
                ratio,
                richardson::MIN_RATIO
            ),
        }
    }
}
