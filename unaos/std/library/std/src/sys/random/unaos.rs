// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! UnaOS: the kernel's random generator, at most `GETRANDOM_MAX` bytes a call.
use unaos_abi::{GETRANDOM_MAX, SYS_GETRANDOM};

use crate::sys::pal::call;

pub fn fill_bytes(mut bytes: &mut [u8]) {
    while !bytes.is_empty() {
        let n = bytes.len().min(GETRANDOM_MAX);
        // SAFETY: `bytes` is writable for `n`.
        let r = unsafe { call(SYS_GETRANDOM, bytes.as_mut_ptr() as u64, n as u64, 0, 0) };
        assert!(r > 0 && r as usize <= n, "the kernel gave no random bytes: {r}");
        bytes = &mut bytes[r as usize..];
    }
}
