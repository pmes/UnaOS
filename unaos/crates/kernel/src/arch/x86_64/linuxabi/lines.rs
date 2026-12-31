// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! What a Linux program wrote to its terminal, given to the shell window line by line. Moved out of `mod.rs` (LEDGER SR10930) for the
//! host tests of `crates/linuxmem-host`.

use super::fd;
use alloc::string::String;

pub fn drain_out(pend: &mut String, out: &mut dyn FnMut(&str), flush: bool) {
    let b = fd::out_take();
    if !b.is_empty() {
        pend.push_str(&String::from_utf8_lossy(&b));
    }
    while let Some(i) = pend.find('\n') {
        let line: String = String::from(pend[..i].trim_end_matches('\r'));
        out(&line);
        pend.drain(..=i);
    }
    if flush && !pend.is_empty() {
        let l = core::mem::take(pend);
        out(&l);
    }
}
