// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! A backtrace takes names from this program's file only if both have the same build ID. The linker writes one only if
//! it is asked to, and the target does not ask yet. Once it does, this file can go.
fn main() {
    println!("cargo::rustc-link-arg-bins=--build-id");
}
