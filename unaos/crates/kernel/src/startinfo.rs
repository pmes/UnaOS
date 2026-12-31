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

#[derive(Default)]
pub struct StartInfo {
    /// Each `NAME=value` ended by a zero byte.
    pub env: Vec<u8>,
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
    crate::sync::Mutex::new(Row { start: StartInfo { env: Vec::new(), folder: None, program: None }, now: None })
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

/// The folder relative paths of the program in `row` start from.
pub fn folder(row: usize, who: &str) -> String {
    with(row, |r| r.now.clone().or_else(|| r.start.folder.clone())).or_else(|| home(who)).unwrap_or_else(|| String::from("/"))
}

pub fn folder_set(row: usize, path: String) {
    let old = with(row, |r| r.now.replace(path));
    drop(old);
}

/// `SYS_START_INFO`'s answer.
pub fn get(row: usize, which: u64, who: &str) -> Result<Vec<u8>, i64> {
    match which {
        START_ENV => Ok(with(row, |r| r.start.env.clone())),
        START_FOLDER => with(row, |r| r.start.folder.clone()).or_else(|| home(who)).map(String::into_bytes).ok_or(ENOENT),
        START_PROGRAM => with(row, |r| r.start.program.clone()).map(String::into_bytes).ok_or(ENOENT),
        _ => Err(EINVAL),
    }
}
