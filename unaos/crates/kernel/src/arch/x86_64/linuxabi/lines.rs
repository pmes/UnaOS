// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! What a Linux program wrote to its terminal, given to the shell window line by line. Moved out of `mod.rs` (LEDGER SR10930) for the
//! host tests of `crates/linuxmem-host`.

use super::fd;
use alloc::string::String;

/// A line that does not end is shown in pieces of this many bytes (SR10931): what the kernel keeps of one is bounded, as a terminal's is.
const LINE: usize = 4096;

/// So many lines a call gives, and those of the kilobyte it is at: as many as the shell window takes without a wait.
const TURN: usize = 512;

/// Give `out` the lines that are complete, and with `flush` all there is. `pend` keeps the rest: less than [`LINE`]. A program can write as
/// fast as `out` takes, and the caller has more to do (Ctrl-C, the time limit, the memory card): a call takes no more than was there
/// when it began, and without `flush` [`TURN`] lines of it (SR10971).
pub fn drain_out(pend: &mut String, out: &mut dyn FnMut(&str), flush: bool) {
    if pend.try_reserve(LINE + 4 - pend.len().min(LINE)).is_err() {
        return; // it stays in `fd::OUT`, which is bounded, for the next time
    }
    let mut b = [0u8; 1024];
    let (mut left, mut lines) = (fd::out_len(), 0);
    while left > 0 && (flush || lines < TURN) {
        let n = fd::out_take(&mut b);
        left = left.saturating_sub(n);
        for part in b[..n].utf8_chunks() {
            let bad = (!part.invalid().is_empty()).then_some(char::REPLACEMENT_CHARACTER);
            for c in part.valid().chars().chain(bad) {
                if c == '\n' {
                    out(pend.trim_end_matches('\r'));
                    pend.clear();
                    lines += 1;
                    continue;
                }
                if pend.len() >= LINE {
                    out(pend);
                    pend.clear();
                }
                pend.push(c);
            }
        }
        if n == 0 {
            break;
        }
    }
    if flush && !pend.is_empty() {
        out(pend);
        pend.clear();
    }
}

/// The person pressed Enter after `typed`: it is shown now, behind what the program last wrote without a line end (SR10971).
pub fn echo(pend: &mut String, typed: &str, out: &mut dyn FnMut(&str)) {
    pend.push_str(typed);
    out(pend.trim_start_matches('\r'));
    pend.clear();
}
