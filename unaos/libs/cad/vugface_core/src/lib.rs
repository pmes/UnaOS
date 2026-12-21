// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `vugface_core` — Vug's face core (VUGFACECORE, LEDGER SR1326; plan arc F1 FACE-CORE-EXTRACT, decision RD-1).
//!
//! CHARTER: Vug — shared-core. Vug (CODEX §2, 3D: "CAD viewing, editing, and CAM/Slicing") has two faces: the host
//! face `vessels/vug-view` (a window on quartzite, the headless PNG witness) and the UnaOS face `unaos/crates/user-vug`
//! (a ring-3 ELF). What a face DOES that is not a window, an input source, a file or a blit lives here, once
//! (BP-shape-2, BP-handlers-4, R104): a face maps its platform's input onto this crate's vocabulary, hands it file
//! bytes, and blits the RGBA frame it answers. MOVED from vessels/vug-view, transcribed, not redesigned.
//!
//! * [`math`]: the f32 vector maths of the camera and raster (a transcription of euclase's; owed VUG-FACE-MATH-ONE).
//! * [`model`]: the ONE seam to mesh_core: the drawn mesh, its BVH pick, its f32 buffers; a file's bytes to a mesh.
//! * [`extrude`]: the profile -> Brep -> Mesh road (brep_core), the design's Body and the pull in progress.
//! * [`view`]: the camera, the navigation presets and the input vocabulary (modifier bits, button numbers).
//! * [`view`] also holds the [`view::View`] and its ORDER: the one sequence in which an input reaches the face's roads
//!   ([`view::View::input`] over the [`view::Input`] vocabulary) and a frame's layers are painted; the rows the host face
//!   still answers itself (its photo and scan roads, owed F1-PHOTO / F1-DEVIATION) are the [`view::Face`] trait's, and
//!   `View<()>` is the UnaOS face (VUGFACECORE2, SR1327).
//! * [`raster`]: the software rasteriser: the frame, the fill, the ground grid, the triad, lines, the profile tint, the
//!   bitmap font.
//! * [`sketch`]: the sketch tools, their inference, the dimension tool, the pull, and the field-editing keys.
//! * [`journal`]: the document, undo / redo, the tree panel, the fix cards, the corner text.
//! * [`fillet`]: the edge tool (fillet / chamfer an edge of the body).
//! * [`cut`]: the pull's operation: which body a profile on a face belongs to, and cut / join / new (VUGFACECUT, SR1343).
//! * [`help`]: THE key table and its in-face reader.
//! * [`study`]: the study screen (VUGSTUDYFACE, SR1443-SR1447): set up, run and read a stress study of the body; the
//!   face runs its job off the input path.
//! * [`session`] (VUGF2 C1): what a file is, where it saves, the document opened over the ground, the save sequence
//!   behind a face's [`session::DiskIo`], the title, the save key, the dirty-close sheet.
//! * [`fixtures`]: documents the tests and the UnaOS face's selftest share.
//!
//! No I/O, no clock, alloc only (BP-vug-4); geometry stays f64 in the cores it calls (BP-vug-1), the camera and raster
//! read mesh_core's f32 buffers on the far side of that seam.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod cut;
pub mod export; // EXPORT (SR1523): a part leaving as STEP or binary STL, bytes only
pub mod extrude;
pub mod fillet;
// SHELL (SR1553): the shell tool.
pub mod shell;
pub mod fixtures; // VUGF2 C1: POCKET, one copy for the tests and the UnaOS face's selftest
pub mod help;
pub mod journal;
pub mod keys; // VUGFACE-KEYNAMES (SR1467): the key names and bits are keyname_core's
pub mod math;
pub mod model;
pub mod raster;
pub mod session; // VUGF2 C1: the face decisions both faces hold (open, save, title, the close sheet)
pub mod sketch;
pub mod study; // VUGSTUDYFACE (SR1443): the study screen
pub mod view;
