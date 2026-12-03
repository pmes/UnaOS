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
//! * [`raster`]: the software rasteriser's primitives (the frame, lines, the profile tint, the bitmap font).
//!
//! No I/O, no clock, alloc only (BP-vug-4); geometry stays f64 in the cores it calls (BP-vug-1), the camera and raster
//! read mesh_core's f32 buffers on the far side of that seam.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod extrude;
pub mod math;
pub mod model;
pub mod raster;
pub mod view;
