// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD7 (LEDGER SR10796) — a file's times, its names, its volume's room, and random bytes: what cargo asks beside `sys.rs`.
//!
//! * `utimensat` (280) sets the times of a file on a UnaFS volume, as the program's person; the record's own change stamp is the
//!   volume's next one, seconds and nanoseconds (SR10806). A FAT file's times are the driver's: `-EPERM`, never a silent yes.
//! * `link` (86) / `linkat` (265): no volume here keeps two names for one file. After the errors Linux finds first (the source,
//!   a taken target) the answer is `-EPERM`, Linux's own word for such a file system; cargo and rustc then copy.
//! * `statfs` (137) / `fstatfs` (138): the room of a UnaFS volume as a person may use it. Another volume does not count its
//!   free room here: `-ENOSYS`, never a made-up number.
//! * `getrandom` (318): the kernel's generator (`rand.rs`), seeded by RDRAND, or by its named fallback.

use super::fd::{self, Kind};
use ::unafs::clock::Stamp;
use alloc::collections::BTreeSet;
use alloc::string::String;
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

/// A file's access, change of contents, and change of record.
pub type Times = [Stamp; 3];

pub fn native_id(pin: &ObjRef) -> Option<u64> {
    if let ObjKey::Native(id) = pin.key { Some(id) } else { None }
}

/// The times of the UnaFS file `native`; of any other its `mtime`, in whole seconds (SR10806).
pub fn times_of(native: Option<u64>, mtime: Option<u64>) -> Result<Times, i64> {
    let Some(id) = native else { return Ok([Stamp { secs: mtime.unwrap_or(0), ns: 0 }; 3]) };
    let r = sys::pin(|| {
        crate::fs::unafs::with_unafs_read(|fs| fs.stat(id).map_err(|_| VfsError::NoSuchPath)).map_err(mount)?
    });
    Ok(times3(&r.map_err(sys::obj_errno)?))
}

/// Access, content, status: the order of `stat`.
pub fn times3(s: &::unafs::fs::Stat) -> Times {
    [Stamp { secs: s.atime, ns: s.atime_ns }, Stamp { secs: s.mtime, ns: s.mtime_ns }, Stamp { secs: s.ctime, ns: s.ctime_ns }]
}

/// A Linux program writes to `pin`. If its volume keeps times to two seconds, that is said, once for the volume and the boot.
pub fn coarse(pin: &ObjRef) {
    static SAID: crate::sync::Mutex<BTreeSet<String>> = crate::sync::Mutex::new(BTreeSet::new());
    if native_id(pin).is_some() {
        return;
    }
    let Ok(name) = crate::fs::bootdisk::live_table().volume_name(&pin.path) else { return };
    let first = x86_64::instructions::interrupts::without_interrupts(|| SAID.lock().insert(name.clone()));
    if first {
        let t = alloc::format!("{}: this volume keeps file times only to two seconds; a file changed within two seconds of a build is not built again\n", name);
        serial_print!("[linuxabi] {}", t);
        fd::out_push(t.as_bytes());
    }
}

pub(super) fn mount(e: MountError) -> VfsError {
    VfsError::Backend(if matches!(e, MountError::Busy) { vfs::BUSY } else { "io" })
}

/// One of `utimensat`'s two times.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Time {
    Now,
    Keep,
    At(Stamp),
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
        (s, n @ 0..=999_999_999) => Ok(Time::At(if s < 0 { Stamp::default() } else { Stamp { secs: s as u64, ns: n as u32 } })), // the record begins at 1970
        _ => Err(-EINVAL),
    };
    Ok([one(0)?, one(16)?])
}

pub(super) fn set_times(pin: &ObjRef, who: &str, t: [Time; 2]) -> i64 {
    let ObjKey::Native(id) = pin.key else { return -EPERM };
    let abs = vfs::native_volume_abs(&crate::fs::bootdisk::live_table(), &pin.path).ok();
    let r = sys::pin(|| {
        crate::fs::unafs::with_unafs_write(|fs: &mut KernelUnaFS| {
            let named = abs.as_deref().filter(|a| fs.resolve_path(a).ok() == Some(id)); // the path only while it names this object
            vfs::native_write_or_say(fs, id, who, pathauth_core::Want::Modify, named)?;
            let i = fs.read_inode(id).map_err(|_| VfsError::Backend("io"))?;
            let now = fs.stamp();
            let pick = |t: Time, secs: u64, ns: u32| match t {
                Time::Now => now,
                Time::Keep => Stamp { secs, ns },
                Time::At(s) => s,
            };
            fs.set_stamps(id, now, pick(t[1], i.mtime, i.mtime_ns), pick(t[0], i.atime, i.atime_ns)).map_err(|_| VfsError::Backend("io"))
        })
        .map_err(mount)?
    });
    r.map_or_else(|e| sys::errno(e, -EPERM), |_| 0)
}

/// The two times of `utimes` and `futimesat`: seconds and microseconds, and no word for "now" or "keep" but a NULL for both now.
fn times_us(p: &LinuxProc, va: u64) -> Result<[Time; 2], i64> {
    let mut b = [0u64; 4];
    for (i, w) in b.iter_mut().enumerate() {
        let mut one = [0u8; 8];
        if va == 0 {
            return Ok([Time::Now; 2]);
        }
        if !va.checked_add(8 * i as u64).is_some_and(|at| p.asp.copy_in(at, &mut one)) {
            return Err(-EFAULT);
        }
        *w = u64::from_le_bytes(one);
    }
    let one = |s: u64, us: u64| match us {
        0..=999_999 => Ok(Time::At(if (s as i64) < 0 { Stamp::default() } else { Stamp { secs: s, ns: us as u32 * 1000 } })),
        _ => Err(-EINVAL),
    };
    Ok([one(b[0], b[1])?, one(b[2], b[3])?])
}

/// `utimensat(dirfd, path, times, flags)`, `futimesat(dirfd, path, times)` and `utimes(path, times)`; `path` NULL = the open file
/// `dirfd` (`futimens`).
fn utimensat(p: &LinuxProc, dirfd: i64, path: u64, t: Result<[Time; 2], i64>, flags: u64) -> i64 {
    let dirfd = dirfd as i32 as i64;
    if flags & !AT_SYMLINK_NOFOLLOW != 0 {
        return -EINVAL;
    }
    let t = match t {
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
    if sys::stat_full(&t, &p.principal).is_ok() {
        -EEXIST
    } else if sys::one_volume(&f, &t) {
        -EPERM
    } else {
        -sys::EXDEV
    }
}

/// `struct statfs` of the UnaFS volume, asked by the name or the open file `at` (`None`: another volume). When a file below that folder
/// was written without room for exact times, the terminal is told, once a boot (SR10806).
fn room(p: &LinuxProc, at: Option<Result<String, u64>>, buf: u64) -> i64 {
    static SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    let Some(at) = at else { return -ENOSYS };
    let r = sys::pin(|| {
        crate::fs::unafs::with_unafs_read(|fs| {
            let id = match &at {
                Ok(name) => fs.resolve_path(name).unwrap_or(0),
                Err(id) => *id,
            };
            (fs.superblock().block_count, fs.free_blocks(), fs.no_room_under(id))
        })
        .map_err(mount)
    });
    let (all, free, inexact) = match r {
        Ok(x) => x,
        Err(e) => return sys::obj_errno(e),
    };
    if inexact && !SAID.swap(true, core::sync::atomic::Ordering::AcqRel) {
        let t = "a file here has no room for exact times (too many attributes): a build may miss an edit, or compile again with nothing changed\n";
        serial_print!("[linuxabi] {}", t);
        fd::out_push(t.as_bytes());
    }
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
    let mt = crate::fs::bootdisk::live_table();
    let native = mt.volume_name(&full).is_ok_and(|v| v == "native");
    room(p, native.then(|| vfs::native_volume_abs(&mt, &full).map_err(|_| 0)), buf)
}

fn fstatfs(p: &LinuxProc, fdn: u64, buf: u64) -> i64 {
    let Some(d) = sys::get(p, fdn) else { return -EBADF };
    let at = match &*fd::lk(&d.k) {
        Kind::File { pin, .. } | Kind::Dir { pin, .. } => native_id(pin).map(Err),
        _ => None,
    };
    room(p, at, buf)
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
        280 => utimensat(p, a[0] as i64, a[1], times(p, a[2]), a[3]),
        261 => utimensat(p, a[0] as i64, a[1], times_us(p, a[2]), 0), // SR10807
        235 if a[0] == 0 => -EFAULT,
        235 => utimensat(p, sys::AT_FDCWD, a[0], times_us(p, a[1]), 0),
        318 => getrandom(p, a[0], a[1], a[2]),
        _ => return None,
    })
}
