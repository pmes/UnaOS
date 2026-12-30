// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD7 (LEDGER SR10796) — a file's times, its names, its volume's room, and random bytes: what cargo asks beside `sys.rs`.
//!
//! * `utimensat` (280) sets the times of a file on a UnaFS volume, as the program's person; the record's own change stamp is the
//!   clock's. A FAT file's times are the driver's: `-EPERM`, never a silent yes.
//! * `link` (86) / `linkat` (265): no volume here keeps two names for one file. After the errors Linux finds first (the source,
//!   a taken target) the answer is `-EPERM`, Linux's own word for such a file system; cargo and rustc then copy.
//! * `statfs` (137) / `fstatfs` (138): the room of a UnaFS volume as a person may use it. Another volume does not count its
//!   free room here: `-ENOSYS`, never a made-up number.
//! * `getrandom` (318): the kernel's generator (`rand.rs`), seeded by RDRAND, or by its named fallback.

use super::fd::{self, Kind};
use super::{sys, LinuxProc};
use crate::fs::openobj::{ObjKey, ObjRef};
use crate::fs::unafs::{KernelUnaFS, MountError};
use crate::fs::vfs::{self, VfsError};

const EPERM: i64 = 1;
const EBADF: i64 = 9;
const EFAULT: i64 = 14;
const EEXIST: i64 = 17;
const EINVAL: i64 = 22;
const ENOSYS: i64 = 38;
const AT_SYMLINK_NOFOLLOW: u64 = 0x100;
const AT_SYMLINK_FOLLOW: u64 = 0x400;
const UTIME_NOW: i64 = 0x3fff_ffff;
const UTIME_OMIT: i64 = 0x3fff_fffe;

fn mount(e: MountError) -> VfsError {
    VfsError::Backend(if matches!(e, MountError::Busy) { vfs::BUSY } else { "io" })
}

/// One of `utimensat`'s two times.
#[derive(Clone, Copy, PartialEq)]
enum Time {
    Now,
    Keep,
    At(u64),
}

fn times(p: &LinuxProc, va: u64) -> Result<[Time; 2], i64> {
    if va == 0 {
        return Ok([Time::Now; 2]);
    }
    let mut b = [0u8; 32];
    if !p.asp.copy_in(va, &mut b) {
        return Err(-EFAULT);
    }
    let word = |i: usize| i64::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7]]);
    let one = |i: usize| match (word(i), word(i + 8)) {
        (_, UTIME_NOW) => Ok(Time::Now),
        (_, UTIME_OMIT) => Ok(Time::Keep),
        (s, 0..=999_999_999) => Ok(Time::At(s.max(0) as u64)), // the record keeps whole seconds from 1970
        _ => Err(-EINVAL),
    };
    Ok([one(0)?, one(16)?])
}

fn set_times(pin: &ObjRef, who: &str, t: [Time; 2]) -> i64 {
    let ObjKey::Native(id) = pin.key else { return -EPERM };
    let abs = vfs::native_volume_abs(&crate::fs::bootdisk::live_table(), &pin.path).ok();
    let r = sys::pin(|| {
        crate::fs::unafs::with_unafs_write(|fs: &mut KernelUnaFS| {
            let named = abs.as_deref().filter(|a| fs.resolve_path(a).ok() == Some(id)); // the path only while it names this object
            vfs::native_write_or_say(fs, id, who, pathauth_core::Want::Modify, named)?;
            let i = fs.read_inode(id).map_err(|_| VfsError::Backend("io"))?;
            let now = crate::clock::try_unix_now().unwrap_or(i.ctime);
            let pick = |t: Time, old: u64| match t {
                Time::Now => now,
                Time::Keep => old,
                Time::At(s) => s,
            };
            fs.set_times(id, now, pick(t[1], i.mtime), pick(t[0], i.atime)).map_err(|_| VfsError::Backend("io"))
        })
        .map_err(mount)?
    });
    r.map_or_else(|e| sys::errno(e, -EPERM), |_| 0)
}

/// `utimensat(dirfd, path, times, flags)`; `path` NULL = the open file `dirfd` (`futimens`).
fn utimensat(p: &LinuxProc, dirfd: i64, path: u64, va: u64, flags: u64) -> i64 {
    let dirfd = dirfd as i32 as i64;
    if flags & !AT_SYMLINK_NOFOLLOW != 0 {
        return -EINVAL;
    }
    let t = match times(p, va) {
        Ok(t) => t,
        Err(e) => return e,
    };
    if t == [Time::Keep; 2] {
        return 0;
    }
    let _park = crate::fs::diskwait::kept();
    let pin = if path == 0 {
        if dirfd == sys::AT_FDCWD {
            return -EFAULT;
        }
        let Some(d) = sys::get(p, dirfd as u64) else { return -EBADF };
        match &*fd::lk(&d.k) {
            Kind::File { pin, .. } | Kind::Dir { pin, .. } => pin.clone(),
            _ => return -EPERM,
        }
    } else {
        let full = match sys::resolve(p, dirfd, path) {
            Ok(f) => f,
            Err(e) => return e,
        };
        if let Err(e) = sys::stat_full(&full, &p.principal) {
            return e;
        }
        match sys::pin(|| crate::fs::openobj::open_obj(&full, true, false, &p.principal)) {
            Ok(x) => x,
            Err(e) => return sys::errno(e, -EPERM),
        }
    };
    set_times(&pin, &p.principal, t)
}

fn linkat(p: &LinuxProc, from: (i64, u64), to: (i64, u64), flags: u64) -> i64 {
    if flags & !AT_SYMLINK_FOLLOW != 0 {
        return -EINVAL;
    }
    let (f, t) = match (sys::resolve(p, from.0, from.1), sys::resolve(p, to.0, to.1)) {
        (Ok(f), Ok(t)) => (f, t),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    if let Err(e) = sys::stat_full(&f, &p.principal) {
        return e;
    }
    if sys::stat_full(&t, &p.principal).is_ok() { -EEXIST } else { -EPERM }
}

/// `struct statfs` of the UnaFS volume.
fn room(p: &LinuxProc, native: bool, buf: u64) -> i64 {
    if !native {
        return -ENOSYS;
    }
    let r = sys::pin(|| crate::fs::unafs::with_unafs_read(|fs| (fs.superblock().block_count, fs.free_blocks())).map_err(mount));
    let (all, free) = match r {
        Ok(x) => x,
        Err(e) => return sys::obj_errno(e),
    };
    let mut s = [0u8; 120];
    // f_type ("UNAF"), f_bsize, f_blocks, f_bfree, f_bavail, f_files, f_ffree, f_fsid, f_namelen, f_frsize
    for (i, v) in [0x554E_4146, ::unafs::BLOCK_SIZE, all, free, free, 0, 0, 0, 255, ::unafs::BLOCK_SIZE].into_iter().enumerate() {
        s[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    if p.asp.copy_out(buf, &s, false) { 0 } else { -EFAULT }
}

fn statfs(p: &LinuxProc, path: u64, buf: u64) -> i64 {
    let full = match sys::resolve(p, sys::AT_FDCWD, path) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if let Err(e) = sys::stat_full(&full, &p.principal) {
        return e;
    }
    let native = crate::fs::bootdisk::live_table().volume_name(&full).is_ok_and(|v| v == "native");
    room(p, native, buf)
}

fn fstatfs(p: &LinuxProc, fdn: u64, buf: u64) -> i64 {
    let Some(d) = sys::get(p, fdn) else { return -EBADF };
    let native = matches!(&*fd::lk(&d.k), Kind::File { pin, .. } | Kind::Dir { pin, .. } if matches!(pin.key, ObjKey::Native(_)));
    room(p, native, buf)
}

/// `getrandom(buf, len, flags)`: at most 32 MiB - 1 a call, as Linux; a short count is a legal answer.
fn getrandom(p: &LinuxProc, va: u64, len: u64, flags: u64) -> i64 {
    const FLAGS: u64 = 7; // GRND_NONBLOCK, GRND_RANDOM, GRND_INSECURE
    if flags & !FLAGS != 0 || flags & 6 == 6 {
        return -EINVAL;
    }
    let (len, mut done) = (len.min(0x1ff_ffff), 0u64);
    let mut b = [0u8; 256];
    while done < len {
        let n = (len - done).min(256);
        crate::rand::drbg_fill(&mut b[..n as usize]);
        if !p.asp.copy_out(va.saturating_add(done), &b[..n as usize], false) {
            return if done == 0 { -EFAULT } else { done as i64 };
        }
        done += n;
        if done % (64 << 10) == 0 && crate::fs::diskwait::pause() {
            break;
        }
    }
    done as i64
}

pub fn handle(p: &LinuxProc, nr: u64, a: [u64; 6]) -> Option<i64> {
    Some(match nr {
        86 => linkat(p, (sys::AT_FDCWD, a[0]), (sys::AT_FDCWD, a[1]), 0),
        265 => linkat(p, (a[0] as i32 as i64, a[1]), (a[2] as i32 as i64, a[3]), a[4]),
        137 => statfs(p, a[0], a[1]),
        138 => fstatfs(p, a[0], a[1]),
        280 => utimensat(p, a[0] as i32 as i64, a[1], a[2], a[3]),
        318 => getrandom(p, a[0], a[1], a[2]),
        _ => return None,
    })
}
