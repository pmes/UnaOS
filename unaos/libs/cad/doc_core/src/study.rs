// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGSTUDYSOLVE (LEDGER SR1371, plan arc D4): a replayed study ([`StudyOut`]) meshed and solved: the one road from the
//! document to a result, which both faces call (vugface_core F4, off the UI thread).
//!
//! THE LIMITS. A document opens and solves on a machine with a 64 MiB window and on a workstation without being edited:
//! the limits that always apply are the CALLER's ([`Limits`]: the largest element count the mesher may make, the bytes
//! the mesh and the study may hold together); a study statement's `elements=` / `budget=` are OPTIONAL caps a person may
//! write, and the smaller of the two applies. A refusal for size is [`StudyFault::TooLarge`], naming which limit refused
//! (the machine's or the document's) and the figure the study needs. The byte limit holds the mesh too: the mesh's heap
//! (`VolMesh::heap_bytes`, its body included) is taken off before fea_core's own budget (`Cost.bytes` bounds the study's
//! own heap, SR1349's rule).
//!
//! THE MESH. A body that still is its opening extrude / revolve is meshed by volmesh_core's swept road against the
//! document's body (`mesh_body_sized`, the profile restamped to the document's ids); any other body by the general road
//! (`mesh_general`); `quarter=` is the size field's curvature rule. Every face a support or load names is resolved again
//! on the body the mesh carries (fea_core, the one resolver), so a word replay resolved names the same face here.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::Tol;
use crate::replay::{StudyOut, StudySweep};
use fea_core::{FeaError, SolveRefusal, Study, StudyResult};
use volmesh_core::{BodyMesh, MeshParams, Refusal as MeshRefusal, SizeField, Sweep, VolMesh};

/// The machine's limits, the caller's: the largest element count the mesher may make and the bytes the mesh and the
/// study may hold together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub elements: u64,
    pub bytes: usize,
}

/// Whose limit refused a study for size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// The caller's [`Limits`] (the machine's).
    Machine,
    /// The study statement's own `elements=` / `budget=` cap (the document's).
    Document,
}

/// A solved study: the mesh (its road and statistics) and fea_core's result.
#[derive(Clone, Debug)]
pub struct Solved {
    pub mesh: BodyMesh,
    pub result: StudyResult,
}

/// Why a study did not solve, by name, at the statement it is about.
#[derive(Clone, Debug, PartialEq)]
pub enum StudyFault {
    /// The study needs `needed` of `what` ("elements" or "bytes"), past `cap`, the smaller of the caller's limit and
    /// the document's; `whose` is the one that refused.
    TooLarge { study: String, line: u32, what: &'static str, needed: u64, cap: u64, whose: Whose },
    /// volmesh_core refused the body (a sharp corner, an unsupported surface, ...), by its own name; `said` the
    /// sentence, a sketch entity or a body edge named as the document writes it.
    Mesh { study: String, line: u32, refusal: MeshRefusal, said: String },
    /// fea_core refused the study at the support or load `id` (the study's own id when the refusal names none):
    /// `error` its own name, `said` the sentence with the statement ids and the face words as written.
    Fea { id: String, line: u32, error: FeaError, said: String },
}

impl fmt::Display for StudyFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StudyFault::TooLarge { study, line, what, needed, cap, whose } => {
                let key = if *what == "elements" { "elements" } else { "budget" };
                match whose {
                    Whose::Machine => write!(
                        f,
                        "TooLarge: study {study} (line {line}) needs {needed} {what}, past this machine's limit of {cap}; a coarser h asks for less"
                    ),
                    Whose::Document => write!(
                        f,
                        "TooLarge: study {study} (line {line}) needs {needed} {what}, past the document's {key}={cap}; raise or remove {key}="
                    ),
                }
            }
            StudyFault::Mesh { said, .. } | StudyFault::Fea { said, .. } => f.write_str(said),
        }
    }
}

impl StudyOut {
    /// fea_core's study of this one on `mesh` (a mesh of `self.body`) under a byte `budget`, every other parameter
    /// fea_core's documented default.
    pub fn study<'a>(&'a self, mesh: &'a VolMesh, budget: usize, tol: Tol) -> Study<'a> {
        let mut s = Study::new(mesh, &self.material, tol);
        s.supports = self.supports.iter().map(|(_, x)| x.clone()).collect();
        s.loads = self.loads.iter().map(|(_, x)| x.clone()).collect();
        s.budget = budget;
        s
    }
}

/// The smaller of the machine's limit and the document's optional cap, and whose it is.
fn cap(machine: u64, doc: Option<u64>) -> (u64, Whose) {
    match doc {
        Some(d) if d <= machine => (d, Whose::Document),
        _ => (machine, Whose::Machine),
    }
}

/// THE road from a replayed study to its result: mesh the body (the swept road when it still is one sweep, else the
/// general road) under the smaller element cap, take the mesh's heap off the smaller byte cap, run fea_core. Every
/// refusal by name at its statement ([`StudyFault`]).
pub fn solve_study(s: &StudyOut, limits: Limits, tol: Tol) -> Result<Solved, StudyFault> {
    let (ecap, ewhose) = cap(limits.elements, s.elements);
    let (bcap, bwhose) = cap(limits.bytes as u64, s.budget);
    let too = |what: &'static str, needed: u64, cap: u64, whose: Whose| StudyFault::TooLarge { study: s.id.clone(), line: s.line, what, needed, cap, whose };
    let params = MeshParams { h: s.h, max_elements: ecap };
    let field = SizeField { per_quarter_turn: s.quarter, faces: Vec::new(), grade: volmesh_core::DEFAULT_GRADE };
    let meshed = match &s.sweep {
        Some(StudySweep::Extrude { profile, frame, dir, length }) => {
            let sw = Sweep::Extrude { profile, frame: *frame, dir: *dir, length: *length };
            volmesh_core::mesh_body_sized(&s.body, &sw, &params, &field, tol)
        }
        Some(StudySweep::Revolve { profile, frame, axis_o, axis_d, angle }) => {
            let sw = Sweep::Revolve { profile, frame: *frame, axis_o: *axis_o, axis_d: *axis_d, angle: *angle };
            volmesh_core::mesh_body_sized(&s.body, &sw, &params, &field, tol)
        }
        None => volmesh_core::mesh_general(&s.body, &params, &field, tol).map(BodyMesh::General),
    };
    let mesh = match meshed {
        Ok(m) => m,
        Err(MeshRefusal::TooLarge { elements, budget }) => return Err(too("elements", elements, budget, ewhose)),
        Err(refusal) => return Err(mesh_fault(s, refusal)),
    };
    let held = mesh.mesh().heap_bytes() as u64;
    if held > bcap {
        return Err(too("bytes", held, bcap, bwhose));
    }
    let study = s.study(mesh.mesh(), (bcap - held) as usize, tol);
    match fea_core::run(&study) {
        Ok(result) => Ok(Solved { mesh, result }),
        Err(FeaError::TooLarge { bytes, .. }) | Err(FeaError::Solve(SolveRefusal::TooLarge { bytes, .. })) => {
            Err(too("bytes", held.saturating_add(bytes as u64), bcap, bwhose))
        }
        Err(error) => Err(fea_fault(s, error)),
    }
}

/// volmesh_core's refusal at the study: `MeshTooCoarse` names its sketch entity (or the body edge, by its durable word)
/// as the document writes it; every other refusal by volmesh_core's own sentence.
fn mesh_fault(s: &StudyOut, refusal: MeshRefusal) -> StudyFault {
    use volmesh_core::Entity;
    let spell = |r: &fea_core::Ref| r.to_word_with(&|e: volmesh_core::EntityId| s.entities.get(&e.0).cloned().unwrap_or_else(|| alloc::format!("{}", e.0)));
    let said = match &refusal {
        MeshRefusal::MeshTooCoarse { entity, h, max_h } => {
            let what = match entity {
                Entity::Segment { src, .. } => alloc::format!("the sketch entity {}", s.entities.get(&src.0).cloned().unwrap_or_else(|| alloc::format!("{}", src.0))),
                Entity::Sweep => String::from("the revolve's widest circle"),
                Entity::Edge { id } => match s.body.edges.iter().position(|e| e.id == *id).and_then(|k| s.body.edge_ref(k as u32).ok()) {
                    Some(r) => alloc::format!("the edge {}", spell(&r)),
                    None => String::from("a circular edge of the body"),
                },
            };
            alloc::format!(
                "study {} (line {}) did not mesh: MeshTooCoarse: at h {h} {what} spans more than 45 degrees of its circle per element edge; h={max_h:.6} or quarter=<n> meshes it",
                s.id, s.line
            )
        }
        // VUGSTUDYLIFT (SR1387): every other refusal that names an entity of the body by its brep Id names it by its
        // durable word as the document writes it (a face by its source word, else its piece word).
        MeshRefusal::UnsupportedSurface { face, kind } => alloc::format!(
            "study {} (line {}) did not mesh: UnsupportedSurface: {} is a {kind:?}; the general mesher takes planes and cylinders",
            s.id, s.line, word_of(s, *face, "face")
        ),
        MeshRefusal::UnsupportedCurve { edge } => alloc::format!(
            "study {} (line {}) did not mesh: UnsupportedCurve: {} is neither a line nor a circle",
            s.id, s.line, word_of(s, *edge, "edge")
        ),
        MeshRefusal::SharpEdge { edge, degrees } => alloc::format!(
            "study {} (line {}) did not mesh: SharpEdge: the faces at {} meet at {degrees:.2} degrees, under {}",
            s.id, s.line, word_of(s, *edge, "edge"), volmesh_core::MIN_EDGE_DIHEDRAL_DEG
        ),
        MeshRefusal::SharpFaceCorner { face, vertex, degrees } => alloc::format!(
            "study {} (line {}) did not mesh: SharpFaceCorner: {} has a {degrees:.2} degree corner at {}, under {}",
            s.id, s.line, word_of(s, *face, "face"), word_of(s, *vertex, "vertex"), volmesh_core::MIN_CORNER_DEG
        ),
        MeshRefusal::NotSwept { id, op } => alloc::format!(
            "study {} (line {}) did not mesh: NotSwept: the body holds {}, which the {op:?} did not make",
            s.id, s.line, word_of(s, *id, "entity")
        ),
        other => alloc::format!("study {} (line {}) did not mesh: {other}", s.id, s.line),
    };
    StudyFault::Mesh { study: s.id.clone(), line: s.line, refusal, said }
}

/// VUGSTUDYLIFT (SR1387): the entity of the study's body carrying `id`, as `the face [word]` / `the edge [word]` /
/// `the vertex [word]` spelled with the document's ids (a face by its source word, else its piece word); one that no
/// word names alone (or an Id the body does not carry) is `a <kind> of the body no word names alone`.
fn word_of(s: &StudyOut, id: volmesh_core::Id, kind: &str) -> String {
    use brep_core::Entity;
    let spell = |r: &brep_core::Ref| r.to_word_with(&|e: volmesh_core::EntityId| s.entities.get(&e.0).cloned().unwrap_or_else(|| alloc::format!("{}", e.0)));
    let b = &s.body;
    let (what, r) = match b.find(id) {
        Some(Entity::Face(f)) => ("face", b.face_ref(f).or_else(|_| b.piece_ref(f))),
        Some(Entity::Edge(e)) => ("edge", b.edge_ref(e)),
        Some(Entity::Vertex(v)) => ("vertex", b.vertex_ref(v)),
        None => (kind, Err(brep_core::NameRefusal::NoSuch { kind: brep_core::RefKind::Face })),
    };
    match r {
        Ok(r) => alloc::format!("the {what} {}", spell(&r)),
        Err(_) => alloc::format!("a {what} of the body no word names alone"),
    }
}

/// fea_core's refusal at the statement it names: the support or load by its index, else the study; the sentence with
/// every `support <k>` / `load <k>` replaced by its statement id and every face word by the document's spelling.
fn fea_fault(s: &StudyOut, error: FeaError) -> StudyFault {
    let (kind, index) = match &error {
        FeaError::NoSuchFace { item, index, .. } | FeaError::AmbiguousFace { item, index, .. } | FeaError::NotCylindrical { item, index, .. } => (*item, *index),
        FeaError::NonFinite { what, index } if *what == "support" || *what == "load" => (*what, *index),
        FeaError::LoadOnSupport { load, .. } | FeaError::BearingAlongAxis { load, .. } | FeaError::FaceSingular { load, .. } => ("load", *load),
        FeaError::RollerNotPlanar { support, .. }
        | FeaError::SupportsConflict { support, .. }
        | FeaError::MovedOffAxis { support, .. }
        | FeaError::MovedFree { support, .. }
        | FeaError::NoSuchNode { support, .. } => ("support", *support),
        _ => ("study", 0),
    };
    let item = match kind {
        "support" => s.supports.get(index).map(|(i, _)| i),
        "load" => s.loads.get(index).map(|(i, _)| i),
        _ => None,
    };
    let (id, line) = item.map(|i| (i.id.clone(), i.line)).unwrap_or((s.id.clone(), s.line));
    let mut text = error.to_string();
    // Longest first, so `support 1` never rewrites inside `support 10`.
    let mut words: Vec<(String, String)> = Vec::new();
    for (k, (i, x)) in s.supports.iter().enumerate() {
        for p in ["support", "roller", "moved cylinder", "moved point", "point support"] {
            words.push((alloc::format!("{p} {k}"), alloc::format!("{p} {}", i.id)));
        }
        if let (Some(r), Some(w)) = (x.face(), &i.face) {
            words.push((r.to_word(), w.clone()));
        }
    }
    for (k, (i, x)) in s.loads.iter().enumerate() {
        for p in ["load", "bearing"] {
            words.push((alloc::format!("{p} {k}"), alloc::format!("{p} {}", i.id)));
        }
        if let (Some(r), Some(w)) = (x.face(), &i.face) {
            words.push((r.to_word(), w.clone()));
        }
    }
    words.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
    // Replace through placeholders so a replacement is never rewritten by a later pattern.
    let mut slots: Vec<String> = Vec::new();
    for (from, to) in &words {
        if text.contains(from.as_str()) {
            let mark = alloc::format!("\u{1}{}\u{1}", slots.len());
            text = text.replace(from.as_str(), &mark);
            slots.push(to.clone());
        }
    }
    for (k, to) in slots.iter().enumerate() {
        text = text.replace(&alloc::format!("\u{1}{k}\u{1}"), to);
    }
    let said = alloc::format!("{id} (line {line}): {text}");
    StudyFault::Fea { id: id.to_string(), line, error, said }
}
