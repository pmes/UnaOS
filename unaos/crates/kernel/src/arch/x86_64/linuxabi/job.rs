// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel. Which programs of a Linux run have the terminal (LEDGER SR11056): the group in front. It reads the keys and gets Ctrl-C;
//! a shell with job control moves it (`TIOCSPGRP`) to each job it starts in front, and back to itself.
//!
//! * Until a program sets one, and again when nobody living is in it, the group of the first program is in front.
//! * Ctrl-C goes to a job in front as `SIGINT`, and only to it. It ends the whole run when the first program's own group is in front, or when a job
//!   that was told once is still there: the way out does not depend on a program.
//! * No program is ever stopped here (`SIGTTIN` does nothing), and a shell that finds another group in front sends itself that signal and asks
//!   again without end. So a caller that is not in front is told that this is no terminal, and goes on without job control. Its `read` is `EIO`.
//! * The terminal is the first program's session's. One that began a session of its own (`setsid`) has none, and no group of it comes in front.
//! * Numbers of groups begin again with each run: what is in front is forgotten at both ends of one (`reset`).

use super::{proc::{self, ProcInfo}, LinuxProc};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU32, Ordering::{AcqRel, Acquire, Release}};

/// 0: the first program's group.
static FRONT: AtomicU32 = AtomicU32::new(0);
/// The group the last Ctrl-C went to.
static TOLD: AtomicU32 = AtomicU32::new(0);

const EPERM: i64 = 1;
const EFAULT: i64 = 14;
const EINVAL: i64 = 22;
const ENOTTY: i64 = 25;
const ESRCH: i64 = 3;

pub fn reset() {
    FRONT.store(0, Release);
    TOLD.store(0, Release);
}

fn group(i: &ProcInfo) -> u32 {
    i.pgid.load(Acquire)
}

fn root() -> Option<Arc<ProcInfo>> {
    proc::find(proc::ROOT_PID.load(Acquire))
}

fn living(g: u32) -> bool {
    proc::snapshot().iter().any(|i| i.is_live() && group(i) == g)
}

/// The group in front; `None`: nobody living is in it.
fn front() -> Option<u32> {
    let g = match FRONT.load(Acquire) {
        0 => group(&*root()?),
        g => g,
    };
    living(g).then_some(g)
}

/// Is a job in front, and not the first program? Atomics alone: the key route asks.
pub fn is_front() -> bool {
    FRONT.load(Acquire) != 0
}

/// May this program read the keys?
pub fn may_read(me: &ProcInfo) -> bool {
    front().is_none_or(|g| g == group(me))
}

/// Ctrl-C was typed. `true`: the run ends.
pub fn interrupt() -> bool {
    let g = FRONT.load(Acquire);
    let Some(first) = root() else { return true };
    if g == 0 || !living(g) || TOLD.swap(g, AcqRel) == g {
        return true;
    }
    proc::kill(&first, -(g as i64), 2);
    false
}

/// `TIOCGPGRP`, `TIOCSPGRP`, `TIOCGSID` on the console. `None`: another request.
pub fn ioctl(p: &mut LinuxProc, me: &ProcInfo, req: u64, arg: u64) -> Option<i64> {
    if !matches!(req, 0x540F | 0x5410 | 0x5429) {
        return None;
    }
    let mine = me.sid.load(Acquire);
    if root().is_some_and(|r| r.sid.load(Acquire) != mine) {
        return Some(-ENOTTY);
    }
    let answer = match req {
        0x540F => match front() {
            Some(g) if g != group(me) => return Some(-ENOTTY),
            _ => group(me),
        },
        0x5429 => mine,
        0x5410 => {
            let mut b = [0u8; 4];
            if !p.asp.copy_in(arg, &mut b) {
                return Some(-EFAULT);
            }
            let g = i32::from_le_bytes(b);
            if g < 1 {
                return Some(-EINVAL);
            }
            let g = g as u32;
            match proc::snapshot().iter().find(|i| !i.reaped.load(Acquire) && group(i) == g) {
                Some(i) if i.sid.load(Acquire) != mine => return Some(-EPERM),
                None if proc::dead_group(g) != Some(g) => return Some(-ESRCH),
                _ => {}
            }
            TOLD.store(0, Release);
            FRONT.store(if root().is_some_and(|r| group(&*r) == g) { 0 } else { g }, Release);
            return Some(0);
        }
        _ => return None,
    };
    Some(if p.asp.copy_out(arg, &answer.to_le_bytes(), false) { 0 } else { -EFAULT })
}
