// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The ONE seam to mesh_core (VUGFACE1, LEDGER SR470). The model itself lives in the face core since VUGFACECORE
//! (SR1326): `vugface_core::model` (the mesh, its BVH, its f32 buffers, a file's bytes to a mesh), re-exported here under
//! its old path. What stays in this face is the FILE: [`open`] and [`read_mesh`] read the path (std::fs) and take its
//! extension (std::path), then hand the bytes to the core.

pub use vugface_core::model::*;

/// Open an STL / OBJ / PLY file through mesh_core's readers (the core's `mesh_from_bytes`): by extension, else by the
/// PLY / STL magic, else OBJ; an STL is welded so the pick and the bounds see one vertex per corner.
pub fn open(path: &str) -> Result<Model, String> {
    let mesh = read_mesh(path)?;
    Model::from_mesh(mesh).map_err(|e| format!("{path}: {e}"))
}

/// VUGFACEDEVIATION (SR525): the readers of [`open`] alone — an STL / OBJ / PLY file to mesh_core's `Mesh`, for a face
/// that needs the f64 mesh itself (the deviation map's scan).
pub fn read_mesh(path: &str) -> Result<mesh_core::Mesh, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    mesh_from_bytes(path, &ext, &bytes)
}
