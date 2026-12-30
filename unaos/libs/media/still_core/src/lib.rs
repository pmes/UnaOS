// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `still_core` — the still-picture formats beside pixel_core (AETHER-ICO, LEDGER SR1700).
//!
//! CHARTER: Facet — shared-core
//!
//! pixel_core is linked by the kernel and holds what the kernel shows. A format only a handler needs lives here, over
//! pixel_core's own decoders, and gives pixel_core's [`Image`] and [`Error`]: icons and cursors ([`ico`]) and,
//! under the feature `tiff`, TIFF (`tiff`, STILL-TIFF SR1702), which a browser does not show and so does not link.
//!
//! Every size and offset in a file is checked against the bytes in hand before memory is taken for it.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

#[cfg(feature = "tiff")]
mod budget;
pub mod ico;
#[cfg(feature = "tiff")]
pub mod tiff;

#[cfg(feature = "tiff")]
pub use budget::Budget;
pub use pixel_core::{Error, Image};
