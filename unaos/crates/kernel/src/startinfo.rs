// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — kernel-by-ruling (R90)
//!
//! NATIVEFILE — what a native program was started with, and its current folder: una-abi's `SYS_START_INFO`, `SYS_FOLDER_GET` and
//! `SYS_FOLDER_SET`. The spawn fills a [`StartInfo`] and calls [`set`] before the child can run; a program started without one has
//! an empty environment and its person's home. The row goes with the program (`handle::forget`).

use alloc::string::String;
use alloc::vec::Vec;

use una_abi::*;

use crate::procslot::SlotVec;

/// Every word and every variable is here with its zero byte, so `env.len() + args.len()` is the number that a spawn holds against its
/// 2 MiB (-E2BIG), counted as std's `Command` counts it.
#[derive(Default)]
pub struct StartInfo {
    /// Each `NAME=value` ended by a zero byte.
    pub env: Vec<u8>,
    /// Each word ended by a zero byte, the program's name first.
    pub args: Vec<u8>,
    /// A whole path from `/`, of a folder that was there.
    pub folder: Option<String>,
    /// The path of the program itself.
    pub program: Option<String>,
}

struct Row {
    start: StartInfo,
    /// The current folder, once the program set one.
    now: Option<String>,
}

const fn row_new() -> crate::sync::Mutex<Row> {
    crate::sync::Mutex::new(Row { start: StartInfo { env: Vec::new(), args: Vec::new(), folder: None, program: None }, now: None })
}

#[cfg(target_arch = "aarch64")]
static ROWS: SlotVec<crate::sync::Mutex<Row>> = SlotVec::new_asid(row_new, row_new());
#[cfg(not(target_arch = "aarch64"))]
static ROWS: SlotVec<crate::sync::Mutex<Row>> = SlotVec::new(row_new, row_new());

fn with<R>(row: usize, f: impl FnOnce(&mut Row) -> R) -> R {
    crate::arch::without_interrupts(|| f(&mut ROWS[row].lock()))
}

/// The slot is claimed: its row exists before anything runs in it.
pub fn warm(row: usize) {
    ROWS.warm(row);
}

/// What the program in `row` is started with, before it can run.
pub fn set(row: usize, start: StartInfo) {
    let old = with(row, |r| core::mem::replace(r, Row { start, now: None }));
    drop(old); // outside the lock
}

/// The program is gone. Interrupts may be masked.
pub fn forget(row: usize) {
    if ROWS.peek(row).is_some() {
        set(row, StartInfo::default());
    }
}

/// The home folder of the person `who` (`user:<name>#<uid>`) is.
fn home(who: &str) -> Option<String> {
    #[cfg(feature = "login")]
    {
        let (name, _) = who.strip_prefix("user:")?.rsplit_once('#')?;
        let mut b = [0u8; crate::fs::users::HOME_MAX];
        let n = crate::fs::users::home_of(name.as_bytes(), &mut b)?;
        return core::str::from_utf8(&b[..n]).ok().filter(|h| h.starts_with('/')).map(String::from);
    }
    #[cfg(not(feature = "login"))]
    {
        let _ = who;
        None
    }
}

fn temp(who: &str) -> Result<String, i64> {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    return crate::fs::diskwait::run(|| crate::fs::tempdir::of(&crate::fs::bootdisk::live_table(), who)).map_err(|e| crate::fs::nativefile::errno(&e));
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    {
        let _ = who;
        Err(ENOENT)
    }
}

/// The folder relative paths of the program in `row` start from.
pub fn folder(row: usize, who: &str) -> String {
    with(row, |r| r.now.clone().or_else(|| r.start.folder.clone())).or_else(|| home(who)).unwrap_or_else(|| String::from("/"))
}

pub fn folder_set(row: usize, path: String) {
    let old = with(row, |r| r.now.replace(path));
    drop(old);
}

/// `SYS_START_INFO`'s answer: the whole length, of which `out(offset, bytes)` was given at most `room` bytes. In pieces, so that no
/// lock is held over the copy and nothing long is left on the stack of a task that is killed in it.
pub fn get(row: usize, which: u64, who: &str, room: usize, mut out: impl FnMut(usize, &[u8]) -> Result<(), i64>) -> Result<usize, i64> {
    if which > START_TEMP {
        return Err(EINVAL);
    }
    if which == START_TEMP {
        let t = temp(who)?;
        return out(0, &t.as_bytes()[..t.len().min(room)]).map(|()| t.len());
    }
    if which == START_FOLDER && with(row, |r| r.start.folder.is_none()) {
        let h = home(who).ok_or(ENOENT)?;
        return out(0, &h.as_bytes()[..h.len().min(room)]).map(|()| h.len());
    }
    let mut piece = [0u8; 1024];
    let mut at = 0;
    loop {
        let (whole, n) = with(row, |r| {
            let all = match which {
                START_ENV => Some(&r.start.env[..]),
                START_FOLDER => r.start.folder.as_deref().map(str::as_bytes),
                START_PROGRAM => r.start.program.as_deref().map(str::as_bytes),
                _ => Some(&r.start.args[..]).filter(|a| !a.is_empty()),
            }?;
            let rest = &all[at.min(all.len())..all.len().min(room).max(at.min(all.len()))];
            let n = rest.len().min(piece.len());
            piece[..n].copy_from_slice(&rest[..n]);
            Some((all.len(), n))
        })
        .ok_or(ENOENT)?;
        if n == 0 {
            return Ok(whole);
        }
        out(at, &piece[..n])?;
        at += n;
    }
}
