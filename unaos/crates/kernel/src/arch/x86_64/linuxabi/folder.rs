// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR11022): the names of a large folder, some of them at a time, so that the kernel never holds a list as long as a
//! program can make a folder; and the turn to make a list, which one program has at a time.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

/// The turn to build a folder's listing, given back when dropped: whoever has it is not ended while it waits for the disk.
pub struct Turn;
static TAKEN: AtomicBool = AtomicBool::new(false);

impl Turn {
    fn take() -> Option<Turn> {
        (!TAKEN.swap(true, Ordering::AcqRel)).then(|| Turn) // not `then_some`: a turn that is made and dropped gives the other's back
    }

    /// Wait for it, no longer than for a disk that stays busy: then -EAGAIN; -EINTR when the program is being ended.
    pub fn wait() -> Result<Turn, i64> {
        let since = crate::arch::ms();
        loop {
            if let Some(t) = Turn::take() {
                return Ok(t);
            }
            if crate::arch::ms() - since > crate::fs::diskwait::BOUND_MS {
                return Err(-11);
            }
            if crate::fs::diskwait::pause() {
                return Err(-4);
            }
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        TAKEN.store(false, Ordering::Release);
    }
}

/// Read a folder's names by `window(from, most)`: the bytes `[from, from + most)` of all its names, each with a line end after it, a
/// folder's with `/` before that. `each` gets a name and whether it is a folder. `Ok(false)`: the folder changed between two windows and
/// a name may be missing or there twice; begin again. Seen by the last name of a window, which the next one begins with.
pub fn read<E>(most: usize, mut window: impl FnMut(u64, usize) -> Result<Vec<u8>, E>, mut each: impl FnMut(&str, bool) -> Result<(), E>) -> Result<bool, E> {
    let (mut at, mut last) = (0u64, Vec::new());
    loop {
        let w = window(at, most)?;
        let Some(new) = w.strip_prefix(last.as_slice()) else { return Ok(false) };
        let Some(end) = new.iter().rposition(|c| *c == b'\n') else {
            return Ok(w.len() < most); // nothing new, or one name fills it, which none can
        };
        for l in new[..end].split(|c| *c == b'\n') {
            let (name, dir) = l.strip_suffix(b"/").map_or((l, false), |n| (n, true));
            if let Ok(name) = core::str::from_utf8(name) && !name.is_empty() {
                each(name, dir)?;
            }
        }
        if w.len() < most {
            return Ok(true);
        }
        let from = new[..end].iter().rposition(|c| *c == b'\n').map_or(0, |i| i + 1);
        at += (last.len() + from) as u64;
        last = new[from..=end].to_vec();
    }
}
