// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! UnaOS-shaped Linux. [`read`] reads UnaOS's Linux ABI layer (Rust source) into a table of what it answers; [`filter`]
//! turns the table into a seccomp filter; [`sup`] is the supervisor that answers what the filter hands it; [`shape`] holds
//! the answers. What the reader cannot derive is one line each in `hand.tsv`, tied to the source by a fingerprint.

pub mod filter;
pub mod names;
pub mod read;
pub mod report;
pub mod shape;
pub mod stamps;
pub mod sup;
pub mod vdso;
