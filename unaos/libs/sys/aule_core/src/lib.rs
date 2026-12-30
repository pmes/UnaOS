// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Aulë — shared-core
//!
//! BUILDWATCH: see every build, what is red in it, and open its live log. `unaos/arroyo` writes one text record per run
//! (`target/runs/<id>/record`) with the steps' logs beside it; this core reads it, decides the state and holds the view.
//! A face only draws [`view::View::paint`]'s rows and hands in keys; a platform only answers [`host::Host`].
//!
//! The record and the logs are data from a stranger: every size is bounded, every text goes through [`clean::clean`] before a
//! face sees it, a log is one file name in the run's own folder, and no input can panic. The view repeats the build's verdict and
//! gives none of its own: a run is `passed` only when its record says so completely ([`model::state`]).

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod board;
pub mod clean;
pub mod host;
pub mod keys;
pub mod log;
pub mod model;
pub mod record;
pub mod view;
pub mod words;

#[cfg(test)]
mod tests;
