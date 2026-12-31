// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD7 (LEDGER SR10803) — `fcntl`'s record locks (F_GETLK, F_SETLK, F_SETLKW), which SQLite, and so cargo, asks for.
//! Advisory, over a byte range of a file, held by a process: they are the object's and not the name's, a fork does not inherit
//! them, and they go when the process closes any descriptor of the file or ends, as POSIX has it. A waiting ask
//! (F_SETLKW) is asked again until it is granted or a signal ends it; two processes that wait for each other are not told
//! EDEADLK. The open-file-description kind (F_OFD_*) stays -EINVAL.

use super::{fd::Kind, sys, LinuxProc};
use alloc::vec::Vec;

const EINVAL: i64 = 22;
const EBADF: i64 = 9;
const EFAULT: i64 = 14;
const EAGAIN: i64 = 11;
/// The most ranges held at once by all programs.
const MOST: usize = 1024;

#[derive(Clone, Copy)]
struct Range {
    ino: u64,
    pid: u32,
    from: u64,
    /// The first byte past it.
    to: u64,
    excl: bool,
}

static HELD: crate::sync::Mutex<Vec<Range>> = crate::sync::Mutex::new(Vec::new());

fn held<R>(f: impl FnOnce(&mut Vec<Range>) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut HELD.lock()))
}

/// Process `pid` closed a descriptor of `ino`, or ended (`None`).
pub fn release(pid: u32, ino: Option<u64>) {
    held(|v| v.retain(|r| r.pid != pid || ino.is_some_and(|i| i != r.ino)));
}

/// `pid` gives up `[from, to)` of `ino`; what it holds on either side stays.
fn cut(v: &mut Vec<Range>, ino: u64, pid: u32, from: u64, to: u64) {
    let mine: Vec<Range> = v.iter().filter(|r| r.ino == ino && r.pid == pid && r.from < to && from < r.to).copied().collect();
    v.retain(|r| !(r.ino == ino && r.pid == pid && r.from < to && from < r.to));
    for r in mine {
        if r.from < from {
            v.push(Range { to: from, ..r });
        }
        if to < r.to {
            v.push(Range { from: to, ..r });
        }
    }
}

/// `fcntl(fd, 5 | 6 | 7, struct flock *)`.
pub fn fcntl(p: &LinuxProc, pid: u32, fdn: u64, cmd: u64, va: u64) -> i64 {
    let Some(d) = sys::get(p, fdn) else { return -EBADF };
    let mut b = [0u8; 32]; // l_type i16, l_whence i16, l_start i64 at 8, l_len i64 at 16, l_pid i32 at 24
    if !p.asp.copy_in(va, &mut b) {
        return -EFAULT;
    }
    let half = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]);
    let word = |i: usize| i64::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7]]);
    let (kind, whence, start, len) = (half(0), half(2), word(8), word(16));
    let (pin, pos) = match &*super::fd::lk(&d.k) {
        Kind::File { pin, pos, read, write, .. } => {
            if cmd != 5 && ((kind == 0 && !*read) || (kind == 1 && !*write)) {
                return -EBADF;
            }
            (pin.clone(), *pos)
        }
        _ => return -EINVAL,
    };
    // The disk is asked when the descriptor's lock is given back (SR10940).
    let base = match whence {
        0 => 0,
        1 => pos,
        2 => match sys::obj_size(&pin) {
            Ok(n) => n,
            Err(e) => return e,
        },
        _ => return -EINVAL,
    } as i64;
    let ino = crate::fs::openobj::ino(&pin);
    let Some(at) = base.checked_add(start) else { return -EINVAL };
    let (from, to) = match len {
        0 => (at, i64::MAX),
        n if n > 0 => (at, at.saturating_add(n)),
        n => (at.saturating_add(n), at),
    };
    if from < 0 || !(0..=2).contains(&kind) || (cmd == 5 && kind == 2) {
        return -EINVAL;
    }
    let (from, to, excl) = (from as u64, to as u64, kind == 1);
    let rival = |v: &Vec<Range>| v.iter().find(|r| r.ino == ino && r.pid != pid && r.from < to && from < r.to && (excl || r.excl)).copied();
    if cmd == 5 {
        match held(|v| rival(v)) {
            None => b[0..2].copy_from_slice(&2i16.to_le_bytes()), // F_UNLCK: it would be granted
            Some(r) => {
                b[0..2].copy_from_slice(&(r.excl as i16).to_le_bytes());
                b[2..4].fill(0);
                b[8..16].copy_from_slice(&r.from.to_le_bytes());
                let n = if r.to == i64::MAX as u64 { 0 } else { r.to - r.from };
                b[16..24].copy_from_slice(&n.to_le_bytes());
                b[24..28].copy_from_slice(&r.pid.to_le_bytes());
            }
        }
        return if p.asp.copy_out(va, &b, false) { 0 } else { -EFAULT };
    }
    held(|v| {
        if kind != 2 {
            if rival(v).is_some() {
                return if cmd == 7 { sys::RETRY } else { -EAGAIN };
            }
            if v.len() + 2 > MOST {
                return -37; // ENOLCK
            }
        }
        cut(v, ino, pid, from, to);
        if kind != 2 {
            v.push(Range { ino, pid, from, to, excl });
        }
        0
    })
}
