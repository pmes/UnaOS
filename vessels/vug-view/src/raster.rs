// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The software rasteriser (VUGFACE1, LEDGER SR470), moved into the face core by VUGFACECORE (SR1326) / VUGFACECORE2
//! (SR1327): `vugface_core::raster`, re-exported here under its old path (the frame this face blits is its `render`).

pub use vugface_core::raster::*;
