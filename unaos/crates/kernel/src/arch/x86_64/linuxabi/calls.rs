// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD7 (LEDGER SR10792) — the last file calls of the Linux programs that answered an error, in a bounded ring. The
//! boot log's own trace stops after a session's first 48 calls, long before a compiler looks for its libraries. The ring is
//! kept only while a fixture asks for it ([`arm`]); otherwise a call costs one atomic load.

use alloc::collections::VecDeque;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, Ordering};

const KEEP: usize = 64;
/// Bytes of a path kept: its end, which names the file.
const TAIL: usize = 96;

static ON: AtomicBool = AtomicBool::new(false);
static RING: crate::sync::Mutex<Ring> = crate::sync::Mutex::new(Ring { path: String::new(), last: VecDeque::new() });

struct Ring {
    /// The path the call under way resolved.
    path: String,
    last: VecDeque<(u64, u32, u64, i64, String)>,
}

fn ring<R>(f: impl FnOnce(&mut Ring) -> R) -> R {
    crate::arch::without_interrupts(|| f(&mut RING.lock()))
}

/// Keep the ring from now on (`true`, empty) or stop.
pub fn arm(on: bool) {
    ring(|r| {
        r.path.clear();
        r.last.clear();
    });
    ON.store(on, Ordering::Release);
}

/// A call resolved `full`.
pub fn path(full: &str) {
    if !ON.load(Ordering::Acquire) {
        return;
    }
    let mut at = full.len().saturating_sub(TAIL);
    while !full.is_char_boundary(at) {
        at += 1;
    }
    let kept = String::from(&full[at..]);
    ring(|r| r.path = kept);
}

/// Does call `nr` read or name a file?
fn of_files(nr: u64) -> bool {
    matches!(nr, 0 | 2 | 4..=6 | 9 | 17 | 19 | 21 | 40 | 76 | 77 | 80 | 82..=84 | 87 | 89 | 137 | 138 | 217 | 257 | 258 | 262 | 263 | 265 | 267 | 269 | 280 | 285 | 332)
}

/// Call `nr` of process `pid` answered `rc`.
pub fn note(pid: u32, nr: u64, rc: i64) {
    if !ON.load(Ordering::Acquire) || !of_files(nr) {
        return;
    }
    let ms = crate::arch::ms();
    ring(|r| {
        let path = core::mem::take(&mut r.path);
        if rc < 0 {
            if r.last.len() == KEEP {
                r.last.pop_front();
            }
            r.last.push_back((ms, pid, nr, rc, path));
        }
    });
}

/// Print the ring, oldest first.
pub fn say(why: &str) {
    let all = ring(|r| core::mem::take(&mut r.last));
    serial_println!("[linuxabi] failed file calls why={} kept={}", why, all.len());
    for (ms, pid, nr, rc, path) in all {
        serial_println!("[linuxabi]   ms={} pid={} {}({}) rc={} path={}", ms, pid, super::sys_name(nr), nr, rc, path);
    }
}
