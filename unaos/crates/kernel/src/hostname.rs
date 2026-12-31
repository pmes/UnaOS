//! CHARTER: Kernel — kernel-by-ruling (R142: the syscall boundary; the machine's name: SYS_HOST_NAME)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The machine's name, one source for the status strip, the name service and `SYS_HOST_NAME`. No machine has a name of its own yet.

/// What the name service answers to, in `.local`.
pub const LABEL: &str = "unaos";
const FIXED: &str = "unaos.local";
const _: () = assert!(FIXED.len() <= una_abi::HOST_NAME_MAX);

pub fn get() -> &'static str {
    FIXED
}
