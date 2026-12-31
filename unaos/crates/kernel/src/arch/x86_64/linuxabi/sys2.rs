// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//! SELFBUILD1 M2 — the Linux syscalls a STATIC TOOLCHAIN reaches beyond the LINUXABI1–3 table (`sys.rs`).
//!
//! Measured, not guessed: `strace` of the staged binaries on the host (tcc 0.9.28rc on glibc 2.39 static, busybox 1.37 on
//! glibc 2.39 static) named the surface; this file answers what `sys.rs` did not. `sys::handle`'s fall-through arm asks
//! [`handle`] before it says `-ENOSYS`, and its `readlink*` arms route here. (SELFBUILD2 moved `rt_sigaction`/`rt_sigprocmask`
//! to `signal.rs`, which delivers, and `clone3` to `thread.rs`.) `rseq` answers `-ENOSYS` ON PURPOSE (the kernels before 4.18
//! did; glibc then runs without rseq), so it is not noted as a gap.

use super::proc::ProcInfo;
use super::LinuxProc;
use alloc::sync::Arc;

const ENOENT: i64 = 2;
const EBADF: i64 = 9;
const EFAULT: i64 = 14;
const EPERM: i64 = 1;
const EINVAL: i64 = 22;
const ENOSYS: i64 = 38;
const ENOTSOCK: i64 = 88;
const SELF_EXE: &[u8] = b"/proc/self/exe";

/// `true` when the NUL-terminated user string at `va` is `/proc/self/exe` (readlink and execve answer it with this image).
pub fn is_self_exe(p: &LinuxProc, va: u64) -> bool {
    p.asp.read_cstr(va, 64).is_some_and(|s| s == SELF_EXE)
}

/// `readlink(path, buf, sz)` (89) / `readlinkat(dirfd, path, buf, sz)` (267). `/proc/self/exe` = the image path; every other
/// existing path is "not a symlink" (`-EINVAL`, the VFS has no symlinks), a missing one `-ENOENT`.
/// `chmod`'s answer (SR10805). The volume keeps no mode: the person may read and write what is theirs, and `stat` calls a file
/// executable by its contents. A mode that takes the owner's read or write away would not hold, so it is refused. The execute bit
/// is not judged: a copy sets it on the file while that is still empty.
fn chmod(mode: u64) -> i64 {
    if mode & 0o600 == 0o600 { 0 } else { -EPERM }
}

/// `chown`'s: every file is user 0's and group 0's to a Linux program; -1 leaves one as it is.
fn chown(uid: u64, gid: u64) -> i64 {
    if [uid, gid].iter().all(|i| matches!(*i as u32, 0 | u32::MAX)) { 0 } else { -EPERM }
}

/// `setrlimit(res, new)`: no limit can be moved, so only the one in force is granted.
pub fn setrlimit(p: &LinuxProc, res: u64, new: u64) -> i64 {
    let mut b = [0u8; 16];
    if res > 15 {
        return -EINVAL;
    }
    if !p.asp.copy_in(new, &mut b) {
        return -EFAULT;
    }
    if b == super::sys::rlimit(res) { 0 } else { -EPERM }
}

pub fn readlink(p: &mut LinuxProc, nr: u64, a: [u64; 6]) -> i64 {
    let (dirfd, path, buf, sz) = if nr == 89 { (super::sys::AT_FDCWD, a[0], a[1], a[2]) } else { (a[0] as i64, a[1], a[2], a[3]) };
    if (sz as i64) <= 0 {
        return -EINVAL;
    }
    if is_self_exe(p, path) {
        let e = p.exe.clone();
        let n = e.len().min(sz.min(4096) as usize);
        return if p.asp.copy_out(buf, &e.as_bytes()[..n], false) { n as i64 } else { -EFAULT };
    }
    match super::sys::resolve(p, dirfd, path) {
        Ok(full) => readlink_rc(&full, &p.principal),
        Err(e) => e,
    }
}

fn put(p: &LinuxProc, va: u64, b: &[u8]) -> i64 {
    if p.asp.copy_out(va, b, false) { 0 } else { -EFAULT }
}

/// `clone` (fork-shaped) tid stores: CLONE_PARENT_SETTID writes the child's tid at `a[2]` in the parent, CLONE_CHILD_SETTID at
/// `a[3]` in the child (pinned to this core: as a rule it has not run yet, but a store that needs a page may wait and let it).
pub fn clone_settid(p: &mut LinuxProc, flags: u64, a: [u64; 6], pid: i64) {
    const CLONE_PARENT_SETTID: u64 = 0x0010_0000;
    const CLONE_CHILD_SETTID: u64 = 0x0100_0000;
    if pid <= 0 {
        return;
    }
    let tid = (pid as u32).to_le_bytes();
    if flags & CLONE_PARENT_SETTID != 0 && a[2] != 0 {
        let _ = p.asp.copy_out(a[2], &tid, false);
    }
    if flags & CLONE_CHILD_SETTID != 0 && a[3] != 0 {
        if let Some(c) = super::proc::snapshot().into_iter().find(|i| i.pid as i64 == pid) {
            if c.lender().is_some() {
                let _ = p.asp.copy_out(a[3], &tid, false); // the caller's memory, whose lock it has (SR11048)
            } else {
                c.store(a[3], &tid);
            }
        }
    }
}

/// The SELFBUILD1 additions. `None` = not answered here either (the caller notes `-ENOSYS`).
pub fn handle(p: &mut LinuxProc, info: &Arc<ProcInfo>, nr: u64, a: [u64; 6]) -> Option<i64> {
    let _ = info;
    Some(match nr {
        // sigaltstack(ss, oss): stack_t { sp, flags:i32, size } = 24 bytes; old = SS_DISABLE (2).
        131 => {
            if a[1] != 0 {
                let mut o = [0u8; 24];
                o[8..12].copy_from_slice(&2u32.to_le_bytes());
                if put(p, a[1], &o) != 0 {
                    return Some(-EFAULT);
                }
            }
            if a[0] != 0 {
                let mut s = [0u8; 24];
                if !p.asp.copy_in(a[0], &mut s) {
                    return Some(-EFAULT);
                }
            }
            0
        }
        334 => -ENOSYS, // rseq: deliberate (see the module note), never noted as a gap; clone3 is SELFBUILD2's (`sys.rs` -> `thread.rs`)
        // sched_getaffinity(pid, len, mask): one CPU — every Linux process is pinned to the verb's core.
        204 => {
            if a[1] < 8 || a[1] & 7 != 0 {
                return Some(-EINVAL);
            }
            let r = put(p, a[2], &1u64.to_le_bytes());
            if r != 0 { r } else { 8 }
        }
        203 => 0,                             // sched_setaffinity: accepted (pinned anyway)
        135 => 0,                             // personality: PER_LINUX
        160 => setrlimit(p, a[0], a[1]),
        90 | 268 => {
            let (dirfd, path, mode) = if nr == 90 { (super::sys::AT_FDCWD, a[0], a[1]) } else { (a[0] as i64, a[1], a[2]) };
            match super::sys::resolve(p, dirfd, path) {
                Ok(full) => super::sys::stat_full(&full, &p.principal).map_or_else(|e| e, |_| chmod(mode)), // PATHAUTH3 R2.3 (SR10269): as the program's person
                Err(e) => e,
            }
        }
        91 | 93 if super::sys::get(p, a[0]).is_none() => -EBADF,
        91 => chmod(a[1]),
        93 => chown(a[1], a[2]),
        92 | 94 | 260 => {
            let (dirfd, path, uid, gid) = if nr == 260 { (a[0] as i64, a[1], a[2], a[3]) } else { (super::sys::AT_FDCWD, a[0], a[1], a[2]) };
            match super::sys::resolve(p, dirfd, path) {
                Ok(full) => super::sys::stat_full(&full, &p.principal).map_or_else(|e| e, |_| chown(uid, gid)),
                Err(e) => e,
            }
        }
        157 => match a[0] {
            15 => 0, // PR_SET_NAME
            16 => put(p, a[1], b"linuxabi\0\0\0\0\0\0\0\0"),
            _ => -EINVAL,
        },
        98 => put(p, a[1], &[0u8; 144]), // getrusage: zero
        100 => {
            // times(buf): zero CPU times; returns clock ticks (CLK_TCK 100)
            if a[0] != 0 && put(p, a[0], &[0u8; 32]) != 0 {
                return Some(-EFAULT);
            }
            (crate::arch::ms() / 10) as i64
        }
        201 => {
            let s = (super::dev::now_ms(0) / 1000) as i64;
            if a[0] != 0 && put(p, a[0], &s.to_le_bytes()) != 0 {
                return Some(-EFAULT);
            }
            s
        }
        229 => {
            // clock_getres: 1 ms (arch::ms)
            if a[1] != 0 {
                let mut t = [0u8; 16];
                t[8..16].copy_from_slice(&1_000_000u64.to_le_bytes());
                if put(p, a[1], &t) != 0 {
                    return Some(-EFAULT);
                }
            }
            0
        }
        51 | 52 => {
            // getsockname / getpeername: no descriptor of this layer is a socket
            if p.fds.get(a[0] as usize).is_some_and(|s| s.is_some()) { -ENOTSOCK } else { -EBADF }
        }
        _ => return super::sys3::handle(p, info, nr, a), // SELFBUILD2 M2: statx, ftruncate, flock, eventfd/epoll, socketpair, sendfile
    })
}

/// PATHAUTH3 R2.3 (SR10269): readlink's answer for a resolved path that is not `/proc/self/exe`, asked as the program's
/// person `who` (the stat every other door asks): no ENOENT oracle on another's tree. Also the witness's
/// `lnx-enoent-oracle` leg.
pub fn readlink_rc(full: &str, who: &str) -> i64 {
    match super::sys::stat_full(full, who) {
        Ok(_) => -EINVAL,
        Err(e) => e,
    }
}
