// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! UnaOS: the words on this program's arguments page (word 0 is the name it was started by).
pub use super::common::Args;
use crate::ffi::OsString;
use crate::sys::pal::arg;

pub fn args() -> Args {
    // SAFETY: on this target an OsStr is any bytes.
    let word = |w: &[u8]| unsafe { OsString::from_encoded_bytes_unchecked(w.to_vec()) };
    Args::new((0..).map_while(arg).map(word).collect())
}
