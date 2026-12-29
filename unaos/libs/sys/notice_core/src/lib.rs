// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Elessar — shared-core
//!
//! What the desktop program does with a notification, without a pixel in it: [`wire`] is the byte form the kernel and the
//! program exchange over `SYS_SHELL` and bus verb 30, [`lay`] is where things sit (logical px), [`model`] is the card
//! stack, the Center and the unread count, [`rules`] is who may show what (`prefs_core::notify::route` is the verdict).

#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod lay;
pub mod model;
pub mod rules;
pub mod wire;
