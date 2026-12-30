//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core, the boundary-representation kernel of the CAD program
//! (docs/dev/USERLAND/VUG.md §4.3 and §5; the sheet docs/dev/blueprint/vug.md).
//!
//! VUGBREP1 (LEDGER SR468) builds:
//! - the topology arena (vertex, edge, co-edge, loop, face, shell, solid) where every face, edge and vertex carries a
//!   persistent [`Id`], minted once in a fixed order (the same input gives the same Ids), plus a [`Name`] saying which
//!   generator made it;
//! - the analytic surfaces (plane, cylinder, cone, sphere, torus), the analytic curves (line, circle, ellipse) and a
//!   rational NURBS curve (de Boor evaluation only), with the closed-form surface/surface intersections through
//!   geom_core's one table (VUGQUADRIC, LEDGER SR1325: planes, cylinders, spheres, plane / cone, plane / torus on the
//!   axis, the coaxial pairs); every other pair is refused by name;
//! - [`validate`] (references, vertex-on-curve, edge-on-surface, loop closure, co-edge pairing, Euler-Poincaré per
//!   shell, planar loop direction, outward shell);
//! - [`primitives`], plus [`extrude`] / [`revolve`] of a sketch_core `Profile` (holes become inner loops);
//! - [`mass`] in closed form per face by the divergence theorem over the exact surfaces;
//! - [`tessellate`] into ONE mesh_core `Mesh` with a stated chord error and a per-triangle face-Id map.
//!
//! Refuse, don't guess: an input the arithmetic cannot decide, or a construction outside the analytic set, returns a
//! named [`Refusal`]. Coordinates are f64 (BP-vug-1). Every comparison takes the caller's `Tol` (BP-vug-2). The crate
//! is pure: no I/O, no clock, no global state (BP-vug-4). Booleans are `boolean` (SR481) and STEP is `step_core` (SR482); fillets and chamfers are `fillet` (SR502); NURBS surfaces and 3MF (VUG-3MF, mesh_core) are owed.
//!
//! VUGBREP2 (LEDGER SR481) builds [`union`] / [`difference`] / [`intersection`] over plane and cylinder faces
//! (src/bool.rs) and point classification by exact ray parity ([`point_in_solid`], src/classify.rs).
//!
//! VUGCOINCIDENT (LEDGER SR1337) lets the booleans take operands whose faces lie on each other (a flush cutter, a boss
//! on a face, a shared wall): coincident faces are imprinted and their fragments classified ON-same / ON-opposite by
//! the one table, [`select`]; a non-manifold result refuses by name.
//!
//! VUGMERGEEDGE (LEDGER SR1348) regularises every boolean's result (src/bool.rs step 6c): two faces of the two
//! operands on one surface become one face, and two edges of one curve meeting at a vertex only their two faces share
//! become one edge, to a fixed point; [`combine`] reports what it merged ([`Regularised`]); a merged face lists its other
//! parts' sources in `Face::also`, and a reference to any part resolves to it ([`answers`], the lift rule).
//!
//! VUGBREPSWAP (LEDGER SR492): the siblings are the real crates by path, re-exported here (the crates themselves for
//! sketch_core's `Edge` / `Loop`, which share names with this crate's topology); src/dep.rs and its shims are gone.
//!
//! VUGBREP3 (LEDGER SR502) builds [`fillet`] / [`chamfer`] of straight edges between two planar faces, convex or
//! concave (src/fillet.rs: the cylinder blend, the chamfer plane; `RadiusTooLarge` and `CornerNotBlended` by name).
//!
//! VUGNAMES (LEDGER SR1331, decision RD-2) builds the reference that survives an upstream edit (src/names.rs): each
//! face carries its [`Source`] (the sketch entity it was swept from, the boolean operand it was kept from, the edge or
//! vertex a blend replaced), edges and vertices are named by the faces that bound them ([`EdgeRef`], [`VertexRef`]),
//! [`Brep::resolve_edge`] and its siblings refuse by name ([`NameRefusal`]), and [`Ref::to_word`] / [`Ref::from_word`]
//! give the stable text; the four-word index form ([`Ref::Name`]) resolves by today's exact-Name rule.
//!
//! VUGPATTERN (LEDGER SR1350, plan arc M4): [`Brep::transformed`] (a rigid motion, geom_core's `Transform` with scale
//! 1) and [`Brep::mirrored`] (a reflection in geom_core's `Plane`), each curve and surface kind mapped exactly
//! (src/motion.rs's table); [`pattern`] repeats a tool along a line or about an axis into a target through THE boolean,
//! one instance at a time, naming instance k's faces `Source::Instance` so a reference survives a change of count
//! (src/pattern.rs); a mirrored face's source is `Source::Mirror`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod build;
// VUGBREP2 (SR481): the file is src/bool/mod.rs (VUGCUT SR1559 split it), the module `boolean`: a root `mod bool` would share the type namespace
// with the primitive `bool` that this file's derive expansions name.
#[path = "bool/mod.rs"]
pub mod boolean;
pub mod classify;
pub mod conic; // CUT-CONE (SR1627): a flat's section of a cone
mod conic2;
pub mod curve;
pub mod cylcyl; // CUT-CROSS (SR1562): two cylinders' section
pub mod conecyl; // CONE-CYL (SR1665)
pub mod conewalk; // HALF-ROUND-KEY (SR1936)
pub mod spoke;
pub mod lean; // SLANTED-ROUND (SR1813)
pub mod torcut; // CUT-TORUS (SR1720)
pub mod ballcut; // CUT-BALL-FACE (SR1930)
mod earcut;
pub mod meshwork;
// VUGBREP3 (SR502): fillets and chamfers.
pub mod fillet;
pub mod mass;
// VUGPATTERN (SR1350): rigid motion, reflection, patterns.
pub mod motion;
pub mod pattern;
// VUGNAMES (SR1331): persistent references.
pub mod names;
pub mod primitives;
mod quad;
// SHELL (SR1552): a wall thickness from a body.
pub mod section; // CUT-SLOPE (SR1626): the curved edges of a cut cylinder face, read one way
pub mod shell;
pub mod surface;
pub mod sweep; // SWEEP-PATH (SR1629): a profile carried along a path
pub mod taper; // EXTRUDE-TAPER (SR1628): an extrude whose walls lean
pub mod tess;
pub mod topo;
pub mod trim; // CUT-CURVED (SR1559): a cut cylinder face's region
pub mod validate;

pub use boolean::{Op, Regularised, combine, difference, faces_named, intersection, select, union};
pub use build::{extrude, revolve};
pub use classify::{Class, Where, in_face_of, point_in_solid};
pub use conic::ConeFlat;
pub use curve::{Curve, Frame, NurbsCurve};
pub use cylcyl::CylCyl;
pub use conecyl::ConeCyl; // CONE-CYL (SR1665)
pub use torcut::{Cutter, TorusCut}; // CUT-TORUS (SR1720)
pub use spoke::{Spoke, square_cuts}; // SPOKE (SR1755)
pub use lean::Lean; // SLANTED-ROUND (SR1813)
pub use fillet::{chamfer, fillet, rim_of, rim_pieces, turn_of};
pub use mass::{Mass, area, centroid, inertia, properties, volume};
pub use pattern::{InstanceFault, Layout, PatternRefusal, Patterned, ROW, Step, pattern, unchanged}; // VUGPATTERN (SR1350)
pub use geom_core::{Plane, Quat, Transform}; // VUGPATTERN (SR1350): the motion argument types, geom_core's own
pub use names::{EdgeRef, NameRefusal, OP_WORDS, ROLE_WORDS, Ref, RefKind, Source, VertexRef, WordRefusal, answers, strip0}; // VUGSTUDYLIFT (SR1386): strip0
pub use sweep::sweep;
pub use taper::extrude_tapered;
pub use surface::{Intersection, Surface, SurfaceKind, intersect};
pub use tess::{Tessellation, mesh_forecast, tessellate, tessellate_counted, tessellate_watched};
pub use topo::{Brep, CoEdge, Edge, Entity, Face, Id, Loop, Name, OpKind, Role, Shell, Solid, UvBox, Vertex};
pub use validate::{Report, validate};
pub use shell::{SHELL_CHORD, SHELL_SAMPLE, shell, shell_words}; // SHELL (SR1552)

pub use geom_core;
pub use geom_core::{Arc2, Degenerate, Tol, Vec2, Vec3};
pub use mesh_core;
pub use mesh_core::Mesh;
pub use sketch_core;
pub use sketch_core::{EntityId, Profile};

/// Every way brep_core says no. Each variant names what was refused, and where an entity is at fault, its [`Id`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    /// A geometric input geom_core calls degenerate (zero vector, zero radius, non-finite, ...).
    Degenerate(geom_core::Degenerate),
    /// An exact predicate could not decide (geom_core's `Predicate::Uncertain`), so the operation does not guess.
    Undecidable,
    /// A construction outside what this crate builds (named).
    Unsupported(&'static str),
    /// No closed-form intersection is implemented for this surface pair (VUG-BREP-SSI owed).
    NotClosedForm { a: SurfaceKind, b: SurfaceKind },
    /// VUGQUADRIC (SR1325): the closed form's branch for this surface pair falls inside the Tol band (geom_core's
    /// `Undecided`: a tangent contact, or a contact on the common axis beside circles), so the pair is refused rather
    /// than given a branch.
    Undecided { a: SurfaceKind, b: SurfaceKind, why: geom_core::Undecided },
    /// An arena index points outside its table (named by the table).
    BadRef { what: &'static str },
    /// An edge's curve does not start or end on its vertex within `Tol.lin`.
    VertexOffCurve { edge: Id, vertex: Id },
    /// A co-edge's curve leaves its face's surface by more than `Tol.lin`.
    EdgeOffSurface { edge: Id, face: Id },
    /// A loop does not close: the co-edge on `edge` does not start where the previous one ended.
    LoopNotClosed { face: Id, edge: Id },
    /// In a closed shell an edge must be used by exactly two co-edges.
    CoEdgeCount { edge: Id, uses: u32 },
    /// The two co-edges of an edge run in the same sense (a face is turned against its neighbour).
    CoEdgeSense { edge: Id },
    /// V - E + F - R = 2(1 - H) has no integer genus H >= 0 for this shell (chi = V - E + F - R).
    Euler { shell: u32, chi: i64 },
    /// A planar face's outer loop is not counter-clockwise (or an inner loop not clockwise) about its outward normal.
    LoopDirection { face: Id },
    /// The shell encloses negative volume: its faces point inward.
    InsideOut { shell: u32 },
    /// A profile's outer loop is not counter-clockwise, or a hole is not clockwise.
    ProfileOrientation,
    /// A revolve profile has material on both sides of the axis.
    ProfileCrossesAxis,
    /// An arc extruded along a direction off the sketch normal would be an elliptic cylinder, which is not in the set.
    ObliqueArc,
    /// A parameter outside its domain (named).
    BadParam(&'static str),
    /// The planar face could not be triangulated (no ear, or a boundary node that does not meet its edge sample).
    Triangulation { face: Id },
    /// The chord bound was not met after the step was halved six times.
    ChordUnreachable { face: Id },
    /// VUGBREP2 (SR481): a boolean met a contact the closed-form road does not settle, named by `what`; `a` is the
    /// first operand's entity, `b` the second's (Ids are per operand). VUGCOINCIDENT (SR1337) settles coincident plane
    /// faces, the supported co-surface cylinder pairs, vertices on edges and faces, and edges on faces and edges; what
    /// still refuses: tangency ("tangent faces", "edge tangent to face", "tangent edges", "tangent curves meet"), a
    /// point contact ("faces touch at a point", "solids meet at a vertex"), a sliver thinner than the tolerance
    /// (`boolean::SLIVER`, which says what to do), "partial overlap of coincident cylinder
    /// faces", "coincident cone, sphere or torus faces", and the safety names "edge meets edge", "section along an
    /// edge", "sub-face sample on a boundary".
    Contact { what: &'static str, a: Id, b: Id },
    /// VUGBREP2 (SR481): the kept faces of a boolean do not sew: this result edge is not used exactly once each way.
    NotClosed { edge: Id },
    /// VUGBREP3 (SR502): a fillet or chamfer this large would reach past a neighbour edge's far end, over another
    /// feature of a face it trims, or into another listed edge's trim; `max` is the bound it reaches (the radius; for a
    /// chamfer d1 at the given d2/d1), and a result needs the parameter below it by more than Tol.lin.
    RadiusTooLarge { edge: Id, max: f64 },
    /// VUGBREP3 (SR502): two or more listed edges meet at this vertex and the corner is not blended. VUGBREPCORNER
    /// (SR512) blends the convex box corner (all three edges, three mutually perpendicular planes, one radius or equal
    /// chamfer distances); `reason` names the rest: "partial" (two of its edges listed, and not a run the chain road takes: SR1690), "degree" (not three edges),
    /// "oblique" (not three perpendicular planes), "concave", "unequal-radii" (a chamfer's d1 != d2). The general
    /// vertex blend is VUG-BREP-3-CORNER-UNEQUAL, owed.
    CornerNotBlended { vertex: Id, reason: &'static str },
    /// CUT-TORUS (LEDGER SR1720): the cut's edge on a torus runs where it crosses itself: the flat, or the side of the round cut, stands
    /// between `under` and `over` from the middle of the ring (torcut.rs).
    CrossesItself { under: f64, over: f64 },
    /// HALF-ROUND-KEY (LEDGER SR1935): a round cut that reaches the side of the round it is set into, where the edge turns too sharply to be followed: it would
    /// have to end `by` mm sooner there (cylcyl.rs `faced`).
    PastSide { by: f64 },
    /// RIM-OPENED (LEDGER SR1752): the ring that eases the rim of `edge`, which something has cut into arcs, does not meet the corner all
    /// round: metal stands proud across it, or the air of a pocket lies under it; `by` is a face of what does.
    RimBlocked { edge: Id, by: Id },
    // SHELL (LEDGER SR1552): what `shell` (src/shell.rs) refuses, each by name; `shell_words` says each as a sentence.
    /// A convex cylinder or torus (a rounded edge) whose radius (a torus: its minor radius) `r` is at most the wall `t`:
    /// its inside copy would close.
    ShellBlend { face: Id, r: f64, t: f64 },
    /// A feature narrower than twice the wall: the faces `a` and `b` are `wall` mm apart at `at`, and their inside
    /// copies `t` from each would cross. Exact for parallel planes and coaxial cylinders, sampled otherwise.
    ShellNarrow { a: Id, b: Id, wall: f64, t: f64, at: Vec3 },
    /// Where faces `a` and `b` meet, the inside copy of their edge would be `length` mm long (<= 0): the feature between
    /// them is narrower than twice the wall `t`.
    ShellCollapse { a: Id, b: Id, length: f64, t: f64 },
    /// A face whose inside copy is not built: a cone or a sphere.
    ShellFace { face: Id, kind: SurfaceKind },
    /// EXTRUDE-TAPER (LEDGER SR1628): the leaning walls use themselves up `depth` mm along, at or before the extrude's end:
    /// `what` happens there; `max` (radians) is the taper that does so just at the end.
    TaperCloses { what: &'static str, depth: f64, max: f64 },
    /// SWEEP-PATH (LEDGER SR1629): a bend of `radius` in the path, and the profile reaches `reach` toward its centre.
    SweepBend { radius: f64, reach: f64 },
    /// SWEEP-MITRE (SR1651): a straight run of the path of `length` mm whose mitred corners take `needs` mm of it on one side.
    SweepRun { length: f64, needs: f64 },
    /// The chosen open face cannot be opened: `why` is "not planar", "has a hole", "tangent to a neighbour" or "not a face
    /// of the body".
    ShellOpen { face: Id, why: &'static str },
}

impl Refusal {
    /// The refusal as a sentence that says what to do, for the ones that carry a figure (the `Unsupported` ones of the same
    /// modules are sentences already).
    pub fn sentence(&self) -> Option<alloc::string::String> {
        match self {
            Refusal::TaperCloses { what, depth, max } => Some(alloc::format!(
                "the taper closes {} mm along, where {what}; make the extrude shorter than that, or the taper less than {} degrees",
                mm(*depth),
                mm(max.to_degrees())
            )),
            Refusal::SweepRun { length, needs } => Some(alloc::format!(
                "a straight run of {} mm in the path is too short for its corners, which take {} mm of it on one side of the profile; make the run longer than that, or the corners less sharp",
                libm::round(length * 1e3) / 1e3,
                libm::round(needs * 1e3) / 1e3
            )),
            Refusal::SweepBend { radius, reach } => Some(alloc::format!(
                "a bend of radius {} mm in the path is tighter than the profile, which reaches {} mm toward its centre; make the bend's radius more than that",
                mm(*radius),
                libm::ceil(*reach * 1e3 - 1e-6) / 1e3
            )),
            Refusal::CrossesItself { under, over } => Some(alloc::format!(
                "the edge of the cut would run where it crosses itself on the rounded edge; keep the flat, or the side of the round cut, less than \
                 {} mm or more than {} mm from the middle of the ring that rounds it",
                mm(*under),
                libm::ceil(*over * 1e3 - 1e-6) / 1e3
            )),
            Refusal::PastSide { by } => Some(alloc::format!(
                "a round cut set across a round face reaches the side of it there, or nearly, where its edge turns too sharply to be followed: end the cut {} mm sooner on that side, \
                 or on both if it stands evenly",
                libm::ceil(*by * 1e3 - 1e-6) / 1e3
            )),
            // CUT-TORUS (LEDGER SR1670), SPOKE (SR1755): a hole at a slant through a rounded rim or a bend's side.
            Refusal::NotClosedForm { a: SurfaceKind::Cylinder, b: SurfaceKind::Torus } | Refusal::NotClosedForm { a: SurfaceKind::Torus, b: SurfaceKind::Cylinder } => {
                Some(spoke::SLANTED.into())
            }
            // CUT-BALL-FACE (LEDGER SR1930): a hole or a bar beside the middle of a ball.
            Refusal::NotClosedForm { a: SurfaceKind::Cylinder, b: SurfaceKind::Sphere } | Refusal::NotClosedForm { a: SurfaceKind::Sphere, b: SurfaceKind::Cylinder } => {
                Some(BESIDE_MIDDLE.into())
            }
            Refusal::RimBlocked { .. } => Some(RIM_BLOCKED.into()),
            // FLAT-INTO-ROUND (LEDGER SR1751): the boolean's contacts, each with its short name after it.
            Refusal::Contact { what, .. } if *what == boolean::SLIVER => Some((*what).into()),
            Refusal::Contact { what, .. } => Some(alloc::format!("{} ({what})", contact_words(what)?)),
            Refusal::CoEdgeCount { .. } => Some(alloc::format!("{} (more than two faces on one edge)", contact_words("solids meet along an edge")?)),
            _ => None,
        }
    }

    /// FLANGE-ON-BEND (LEDGER SR1753): what any refusal says to a person: its sentence, the words it carries, or what it was about. Never the
    /// program's own dump of it.
    pub fn words(&self) -> alloc::string::String {
        use alloc::string::ToString;
        if let Some(s) = self.sentence() {
            return s;
        }
        match self {
            // SLANTED-EDGE (SR1811): these name a step of the road and say nothing to do.
            Refusal::Unsupported(what) if STEPS.contains(what) => {
                "that cut leaves a round face in a shape that is not built; move one of the bodies a little, or make the cuts in another order".into()
            }
            Refusal::Unsupported(what) if what.starts_with("fillet ") && !what.contains(':') => {
                "that edge cannot be rounded or chamfered yet; pick another, or ease it before the cuts beside it".into()
            }
            Refusal::Unsupported(what) => what.to_string(),
            Refusal::BadParam(what) => alloc::format!("the {what} given makes no shape; it must be greater than zero"),
            Refusal::NotClosedForm { a, b } => alloc::format!(
                "{} and {} cut into each other there along an edge that is not built; keep them apart, or change the size or the place of one",
                kind_words(*a),
                kind_words(*b)
            ),
            // HALF-ROUND-FOOT (LEDGER SR1815): both faces do come to the point on the axis.
            Refusal::Undecided { why: geom_core::Undecided::OnAxis, .. } => {
                "a rounded or tapered face comes to a point in its middle, and the other body's face runs through that point; move the cut so that it \
                 takes the point right away, or blunt the point by a small flat first".into()
            }
            Refusal::Undecided { a, b, .. } => alloc::format!(
                "{} and {} only touch there, or as good as; move one into the other a little, or clear of it",
                kind_words(*a),
                kind_words(*b)
            ),
            Refusal::RadiusTooLarge { max, .. } => alloc::format!("the rounding or chamfer runs into another edge there; keep it under {} mm", mm(*max)),
            Refusal::CornerNotBlended { .. } => "the edges meet at a corner whose rounding is not built; round all three edges there by one size, or leave the corner square".into(),
            Refusal::Contact { what, .. } => alloc::format!("the two bodies touch there in a way that is not built ({what}); move one of them a little"),
            Refusal::ObliqueArc => "a round outline is pushed along a slant, which makes no round wall; push it square to its sketch".into(),
            Refusal::ProfileCrossesAxis => "the outline lies on both sides of the line it is turned about; keep it on one side".into(),
            Refusal::Degenerate(_) => "a length or a direction there comes to nothing; check the figures".into(),
            // NEAR-OUTLINES (SR1999).
            Refusal::Triangulation { .. } => "two edges of a face run so close to each other there that the face cannot be drawn between them; move one of them further off, or onto the \
                                              other".into(),
            _ => "the shape could not be made there; change its size or its place a little".into(),
        }
    }
}

/// The boolean's own names for a step it does not take (src/bool, src/trim.rs).
const STEPS: [&str; 9] = [
    "oblique cut on a curved face",
    "partial cut across a curved face",
    "pierced curved face boundary off the cut grid",
    "split of a cone or sphere face",
    "section on a cone, sphere or torus face",
    "trimmed curved face",
    "a cone of zero slope",
    "an ellipse or NURBS edge, or an edge against a cone, sphere or torus face",
    "ellipse or NURBS edge on a planar face in a boolean",
];

/// Down to a thousandth of a millimetre.
fn mm(x: f64) -> f64 {
    libm::floor(x * 1e3) / 1e3
}

fn kind_words(k: SurfaceKind) -> &'static str {
    match k {
        SurfaceKind::Plane => "a flat face",
        SurfaceKind::Cylinder => "a round face",
        SurfaceKind::Cone => "a tapered face",
        SurfaceKind::Sphere => "a ball face",
        SurfaceKind::Torus => "a rounded edge or a bend",
    }
}

/// CUT-BALL-FACE (LEDGER SR1930): what a round hole or bar says that passes beside a ball's middle.
pub const BESIDE_MIDDLE: &str = "a round hole or bar passes beside the middle of a ball face at a slant to the line the ball was turned about, and that edge is not built yet; let its \
                                 line run through the ball's middle, or along the line the ball was turned about, or keep it clear of the ball";

/// RIM-OPENED (LEDGER SR1752): what a rim says that something stands across.
pub const RIM_BLOCKED: &str = "something stands in the way of that rounding or chamfer: metal that stands proud across the rim (a fin, a key above its \
                               shaft), or a pocket across the foot; ease the edge before that is added, or keep it clear of the rim";

/// FLAT-INTO-ROUND (LEDGER SR1751): what the boolean met, and what to do about it, by a contact's short name.
fn contact_words(what: &str) -> Option<&'static str> {
    Some(match what {
        "tangent faces" => {
            "a flat and a round only touch along a line there, and the flat runs on past it (a rod lying on a plate, a hole that grazes a side); \
             move one into the other a little, or clear of it"
        }
        "tangent edges" => "an edge only touches a round edge there and runs on past it; move one of them a little, or make one narrower",
        "edge tangent to face" => "an edge only touches a round face there and runs on past it; move one of them a little, or change its size a little",
        "tangent curves meet" => "two edges run into each other there without an angle between them; move one of them a little, or change its size a little",
        "faces touch at a point" => "two faces only touch at a point there; move one of them a little into the other, or clear of it",
        "edge meets edge" | "sub-face sample on a boundary" | "section along an edge" => {
            "two edges lie within a few millionths of a millimetre of each other there and do not meet; draw them at the same place, or further apart"
        }
        "solids meet at a vertex" => "the bodies would hang together at one point only; let them overlap, or keep them apart",
        "solids meet along an edge" => "the bodies would hang together along one edge only; let them overlap, or keep them apart",
        "partial overlap of coincident cylinder faces" => {
            "two round faces of one size and axis lie on each other over part of their turn only; make one a little larger, or draw both as one outline"
        }
        "coincident cone, sphere or torus faces" => "two tapered or rounded faces lie on each other; make one a little larger, or draw both as one outline",
        "fillet regions meet" => "two of the roundings or chamfers run into each other; make them smaller, or do one after the other",
        _ => return None,
    })
}

impl From<geom_core::Degenerate> for Refusal {
    fn from(d: geom_core::Degenerate) -> Self {
        Refusal::Degenerate(d)
    }
}
