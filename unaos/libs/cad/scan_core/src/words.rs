//! CHARTER: Vug (CODEX §2, 3D) — shared-core: what scan_core's refusals say to a person (FILE-NOTE-NAMES, LEDGER SR1812), once, for the face and the scan
//! tool: what is wrong and what to change, as brep_core's `Refusal::words` and doc_core's `words.rs` have it. Counts from 1, figures in mm; no match
//! has a `_` arm, so a new refusal does not compile until it is said.

use crate::{ScanError, Topo};
use crate::deviation::{DesignError, DeviationError};
use crate::fit::FitError;
use crate::fuse::{FuseError, PrbError};
use crate::gdt::{DatumError, GdtSpecError};
use crate::graph::{GraphError, Refused};
use crate::pose::TrackError;
use alloc::format;
use alloc::string::String;
use probe_core::FrameError;
use probe_core::recording::RecordingError;

/// To a thousandth of a millimetre.
fn mm(x: f64) -> f64 {
    libm::round(x * 1e3) / 1e3
}

/// A frame of the probe's (probe_core's own type).
pub fn frame(e: &FrameError) -> String {
    match e {
        FrameError::Empty => "the picture has no width or no height; record it again".into(),
        FrameError::StrideTooShort { .. } => "a row of the picture is shorter than its width says; record it again".into(),
        FrameError::OddWidth => "the picture is an odd number of dots wide, and this kind holds them in pairs; record it with an even width".into(),
        FrameError::Short { .. } => "the picture is cut short; record it again".into(),
    }
}

/// A .prb recording (probe_core's own type).
pub fn recording(e: &RecordingError) -> String {
    match e {
        RecordingError::Empty => "the recording is empty; record it again".into(),
        RecordingError::Header { index, .. } => format!("part {} of the recording does not read, so the file is no recording or is damaged; record it again", index + 1),
        RecordingError::Truncated { index, .. } => format!("the recording is cut short in its part {}; record it again", index + 1),
        RecordingError::Frame { index, error, .. } => format!("part {} of the recording: {}", index + 1, frame(error)),
        RecordingError::Encode { index, .. } => format!("part {} cannot be written as a recording; record it again", index + 1),
    }
}

/// A mesh whose edges do not make plain loops (mesh_core's own type).
pub fn topo(e: &Topo) -> String {
    match e {
        Topo::IndexOutOfRange { .. } => "a triangle names a point that is not there; scan again".into(),
        Topo::NonManifold { uses, .. } => format!("{uses} triangles meet on one edge of the surface, where two is the most; scan with a coarser grid"),
        Topo::Inconsistent { .. } => "two triangles side by side face opposite ways; scan with a coarser grid".into(),
        Topo::NonManifoldVertex { .. } => "two edges of the surface touch at one point; scan with a coarser grid".into(),
        Topo::NotClosed { boundary_edges } => format!("the surface is open along {boundary_edges} edges; scan the part from more sides"),
    }
}

/// `--gdt`, `gdt`: a tolerance on a face the design has not.
pub fn no_face(face: &str) -> String {
    format!("the design has no face called {face}; give a name as the report lists it")
}

/// A tolerance of a kind this face's surface does not take.
pub fn not_that_kind(face: &str, kind: &str) -> String {
    match kind {
        "flatness" => format!("{face} is not flat, so it has no flatness; name a flat face"),
        "cylindricity" => format!("{face} is not a round shaft or hole, so it has no cylindricity; name one that is"),
        "position" => format!("{face} is not a round shaft or hole, so it has no position; name one that is"),
        k => format!("{face} takes no {k}; name another face"),
    }
}

/// A datum on a face the design has not.
pub fn no_datum_face(label: char, face: &str) -> String {
    format!("datum {label}: {}", no_face(face))
}

/// A design with no body in it.
pub fn no_body() -> String {
    "the design has no body to measure against; draw one first".into()
}

/// A body of the design that makes no mesh.
pub fn tessellate(solid: &str, error: &brep_core::Refusal) -> String {
    format!("body {solid} cannot be measured against: {}", error.words())
}

/// A body whose mesh names a face it has not.
pub fn face_lost(solid: &str) -> String {
    format!("a face of body {solid} was lost in its mesh; change the design a little")
}

impl Refused {
    pub fn words(&self) -> String {
        match self {
            Refused::Lost { residual_mm, .. } if residual_mm.is_finite() => format!("the two pictures lie {} mm apart when laid together; pass the start again, slower", mm(*residual_mm)),
            Refused::Lost { .. } => "the two pictures show nothing in common; pass the start again, slower".into(),
            Refused::Gate { frac, rms_mm } => format!("only {:.0} % of the picture lies on the other, {} mm off; pass the start again, from nearer the same place", frac * 100.0, mm(*rms_mm)),
            Refused::Slid { deg, mm: d } => format!("laying the two together moves the picture {} mm and {deg:.1} degrees, too far to be the same place; pass the start again, slower", mm(*d)),
            Refused::NoFrame { frame } => format!("there is no picture {}; give every picture of the way round", frame + 1),
            Refused::Scan(e) => e.words(),
        }
    }
}

impl ScanError {
    pub fn words(&self) -> String {
        match self {
            ScanError::NotDepth { .. } => "the picture is not one of distances; use the probe's depth stream".into(),
            ScanError::SizeMismatch { frame: (w, h), intrinsics: (a, b) } => format!("the picture is {w} by {h} dots and the lens figures are for {a} by {b}; use those that go with it"),
            ScanError::NoFocal => "the lens figures have no focal length; give fx and fy".into(),
            ScanError::IntrinsicsChanged => "the lens figures change from one picture to the next; scan with one setting".into(),
            ScanError::NoDepth => "the picture holds no distance at all; aim the probe at the part, neither too near nor too far".into(),
            ScanError::NoOverlap => "the picture shows nothing the scan already has; move the probe less between pictures".into(),
            ScanError::VoxelTooFine { .. } => "the scan's grid is too fine for all it covers; make the grid coarser, or scan less at once".into(),
            ScanError::BadVoxel { voxel_mm } => format!("the scan's grid is given as {voxel_mm} mm; give more than 0, as 4"),
            ScanError::BadTrunc { trunc_mm, voxel_mm } => format!("the scan's band is {} mm and its grid {} mm; make the band twice the grid or more", mm(*trunc_mm), mm(*voxel_mm)),
            ScanError::NoFrames => "there is no picture to make a surface from; record some".into(),
            ScanError::NoSurface => "no surface came out of the pictures; move closer, and take the part from more sides".into(),
        }
    }
}

impl TrackError {
    pub fn words(&self) -> String {
        match self {
            TrackError::NoModel => "there is no first picture to follow from; begin with one that shows the part".into(),
            TrackError::Lost { residual_mm, .. } if residual_mm.is_finite() => {
                format!("the probe's place was lost: the picture lies {} mm off the scan; go back to where it was last good, and move slower", mm(*residual_mm))
            }
            TrackError::Lost { .. } => "the probe's place was lost: nothing in the picture is on the scan; go back to where it was last good, and move slower".into(),
            TrackError::GravityDisagrees { deg } => format!("the probe's place and its own sense of down are {deg:.1} degrees apart; go back to where it was last good, and move slower"),
            TrackError::Scan(e) => e.words(),
        }
    }
}

impl DeviationError {
    pub fn words(&self) -> String {
        match self {
            DeviationError::EmptyScan => "the scan has no points; scan again".into(),
            DeviationError::EmptyDesign => no_body(),
            DeviationError::FaceCount { .. } | DeviationError::FaceIndex { .. } => "the design's faces and its mesh do not go together; change the design a little".into(),
            DeviationError::NoAlignment { rms_mm, pairs } if rms_mm.is_finite() && *pairs > 0 => {
                format!("the scan does not lie on the design: {} mm off where the two were matched; check that it is this part, or start with the two nearer each other", mm(*rms_mm))
            }
            DeviationError::NoAlignment { .. } => "the scan is nowhere near the design; check that it is this part, or start with the two nearer each other".into(),
            DeviationError::Unconstrained { .. } => "the scan could slide along the design, as it shows too few of its sides; scan more sides of the part".into(),
        }
    }
}

impl DesignError {
    pub fn words(&self) -> String {
        match self {
            DesignError::Tessellate { solid, error } => tessellate(solid, error),
            DesignError::FaceId { solid, .. } => face_lost(solid),
            DesignError::Design(e) => e.words(),
        }
    }
}

impl FitError {
    pub fn words(&self) -> String {
        match self {
            FitError::TooFewPoints { have, need } => format!("there are {have} points and {need} are needed; scan more of it"),
            FitError::NormalsMismatch { .. } => "the points and the directions they face do not go together; scan again".into(),
            FitError::NoConsensus => "no plain shape fits enough of the points; scan more of it, or closer".into(),
        }
    }
}

impl GraphError {
    pub fn words(&self) -> String {
        match self {
            GraphError::TooManyNodes { nodes, max } => format!("the way round has {nodes} stops, and {max} is the most; scan it in two parts"),
            GraphError::Singular => "the pictures do not say where all the others stand; scan with more overlap".into(),
        }
    }
}

impl FuseError {
    pub fn words(&self) -> String {
        match self {
            FuseError::Volume(e) => e.words(),
            FuseError::Integrate { frame, error } => format!("picture {}: {}", frame + 1, error.words()),
            FuseError::Track { frame, error } => format!("picture {}: {}", frame + 1, error.words()),
            FuseError::NoFrame { frame } => format!("there is no picture {}; give as many places as pictures", frame + 1),
        }
    }
}

impl PrbError {
    pub fn words(&self) -> String {
        match self {
            PrbError::Recording(e) => recording(e),
            PrbError::NoDepthFrames => "the recording holds no picture of distances; record the probe's depth stream".into(),
            PrbError::NoDepthUnits { index } => format!("part {} of the recording does not say how long its unit of distance is; record it again", index + 1),
            PrbError::NoIntrinsics { index } => format!("part {} of the recording has no lens figures; record it again", index + 1),
            PrbError::Fuse(e) => e.words(),
            PrbError::Extract(e) => e.words(),
        }
    }
}

impl DatumError {
    pub fn words(&self) -> String {
        match self {
            DatumError::NoFace { label, .. } => format!("datum {label} names a face that is not on the design; name another"),
            DatumError::DatumSurface { label: 'A', .. } => "datum A is a flat face, and this is not one; name a flat".into(),
            DatumError::DatumSurface { label, .. } => format!("datum {label} is a flat face, or a round one along datum A; name one of those"),
            DatumError::DatumFit { label, n, .. } => format!("datum {label} has {n} scanned points well inside it, too few to stand on; scan that face, or name a larger one"),
            DatumError::Degenerate { label } => format!("datum {label} runs the way of the ones before it, and so fixes nothing; name a face that stands across them"),
        }
    }
}

impl GdtSpecError {
    pub fn words(&self) -> String {
        match self {
            GdtSpecError::GdtFace => "a tolerance is written <face>=<kind>:<mm>, as top=flatness:0.2; this has no face before an =".into(),
            GdtSpecError::GdtKind { kind } if kind.is_empty() => "a tolerance is written <face>=<kind>:<mm>, as top=flatness:0.2; this has no kind".into(),
            GdtSpecError::GdtKind { kind } => format!("there is no tolerance called {kind}; there are {}", crate::gdt::KINDS),
            GdtSpecError::BadTol { tol } => format!("a tolerance is a length above 0 mm, and this is {tol}; write one, as 0.2"),
            GdtSpecError::BadUz { uz } => format!("@{uz} moves the zone of a profile and is a length in mm; write it after a profile only, as profile:0.4@0.1"),
        }
    }
}
