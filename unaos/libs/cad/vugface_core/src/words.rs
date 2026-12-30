// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! What the screen says of its own refusals (DEBUG-NAMES, LEDGER SR1758): a sketch that does not solve, an edge kept by its number, a file that is
//! no mesh, a body no file can hold. A document's refusals are doc_core's (`What::words`, `Fault::words`), a shape's brep_core's. One sentence a
//! line, what is wrong and what to change; no match has a `_` arm.

use alloc::format;
use alloc::string::String;
use mesh_core::{obj::ObjError, ply::PlyError, stl::StlError};

pub fn sketch(e: &sketch_core::Refusal) -> String {
    match e {
        sketch_core::Refusal::Conflicting(_) => "that cannot hold together with the rules before it; take one away, or change a figure".into(),
        sketch_core::Refusal::Redundant(_) => "the sketch holds that already; leave it out".into(),
        sketch_core::Refusal::Diverged => "the sketch does not settle; take away the rule added last".into(),
    }
}

/// What is typed as a dimension and is no length, or no figure at all.
pub const NO_LENGTH: &str = "a length is greater than 0; type one, as 12.5";
pub const NO_FIGURE: &str = "that is no figure; type one, as 12.5";
/// A dimension whose line, circle or corner is not there, or does not make what it measures.
pub const NOTHING_TO_MEASURE: &str = "there is nothing there to measure; pick the lines or the points again";

/// Why an edge is kept in the document by its number and not by its two faces.
pub fn by_number(e: &brep_core::NameRefusal) -> &'static str {
    use brep_core::NameRefusal as N;
    match e {
        N::Ambiguous { .. } => "kept by its number, as its name fits more than one edge; a change to the sketch may move it to another edge",
        N::NotManifold { .. } => "kept by its number, as the faces round one of its corners do not close; a change to the sketch may move it to another edge",
        N::SourceGone { .. } | N::NoSuch { .. } | N::WrongKind { .. } => NO_NAME,
    }
}

/// An edge between faces the document has no words for.
pub const NO_NAME: &str = "kept by its number, as it has no name in the document; a change to the sketch may move it to another edge";

pub fn stl(e: &StlError) -> String {
    match e {
        StlError::TooShort { .. } | StlError::CountMismatch { .. } => "the file is cut short, or is no STL file; export it again".into(),
        StlError::Ascii { line, expected } => format!("line {line} does not read as STL, where {expected} goes; export the file again"),
        StlError::Number { line } => format!("line {line} holds something that is no number; export the file again"),
        StlError::NotStl => "the file begins as an STL file and is not one; export it again".into(),
    }
}

pub fn ply(e: &PlyError) -> String {
    match e {
        PlyError::NotPly => "the file is no PLY file; export it again".into(),
        PlyError::Header { line } => format!("line {line} of the file's header does not read; export it again"),
        PlyError::Format(f) => format!("the file is written in the form {f}, which is not read; export it as ascii or binary"),
        PlyError::Type(t) => format!("the file holds figures of the kind {t}, which are not read; export it with plain numbers"),
        PlyError::NoVertexXyz => "the file has no points with x, y and z; export the mesh with its points".into(),
        PlyError::NoFaceList => "the file has points and no faces; export the mesh with its faces".into(),
        PlyError::Truncated { .. } => "the file is cut short; export it again".into(),
        PlyError::Number { line } => format!("line {line} holds something that is no number; export the file again"),
        PlyError::IndexOutOfRange { face, .. } => format!("face {} names a point that is not in the file; export it again", face + 1),
        PlyError::ShortFace { face } => format!("face {} has fewer than three corners; mend the mesh and export it again", face + 1),
    }
}

pub fn obj(e: &ObjError) -> String {
    match e {
        ObjError::Number { line } => format!("line {line} lacks a number, or holds something that is none; export the file again"),
        ObjError::ZeroIndex { line } | ObjError::IndexOutOfRange { line, .. } => format!("line {line} names a point that is not in the file; export it again"),
        ObjError::ShortFace { line, .. } => format!("the face on line {line} has fewer than three corners; mend the mesh and export it again"),
        ObjError::Utf8 => "the file is no text, so no OBJ file; export it again".into(),
    }
}

/// Why no STEP file is written of a body. The reader's own refusals cannot come from the writer.
pub fn step(e: &step_core::Refusal) -> String {
    use step_core::Refusal as S;
    match e {
        S::Unwritable { what: "solid with a void shell" } => "the body has a hollow with no way in, which this STEP writer cannot say; open the hollow, or save an STL file".into(),
        S::Unwritable { .. } => "the body holds something this STEP writer cannot say; save an STL file, or change the shape a little".into(),
        S::Geometry { refusal, .. } => refusal.words(),
        S::Syntax { .. } | S::UnterminatedString { .. } | S::DuplicateInstance { .. } | S::Undefined { .. } | S::UnknownEntity { .. } | S::ParamCount { .. } | S::ParamType { .. }
        | S::Unsupported { .. } | S::Units { .. } | S::NoShape | S::Over(_) => "the STEP file could not be made; save an STL file, or change the shape a little".into(),
    }
}
