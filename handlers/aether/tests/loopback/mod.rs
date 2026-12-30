// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Only the fetch gate's part of exec-benchowed's file of this name (SR10575). The loopback guard itself (SR1885) needs
//! `gneiss_pal::api::dial::set_guard`, which this branch does not have: NOTHING here watches the engine's own requests.
//! At the join with that branch, take its file whole.

#[path = "../../../../unaos/libs/test_fetch.rs"]
pub mod test_fetch;
