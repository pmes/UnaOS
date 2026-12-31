// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//! SELFBUILD2 M2 (B349) — the file and IPC syscalls the host rustc made that the shim did not answer (SELFBUILD1's measured
//! table): `statx` (152 calls in the rustc trace), `ftruncate`/`truncate`/`fallocate`, `flock`, `eventfd2` + `epoll_*` and
//! `socketpair(AF_UNIX)` + `sendto`/`recvfrom` (the jobserver / helper thread), and `sendfile` (busybox `cat`, measured on the
//! SELFBUILD2 probe). `sys2::handle`'s fall-through asks [`handle`] before `-ENOSYS`.
//!
//! The three new descriptor kinds ride one `fd::Kind::Ext` variant, so `sys.rs` only routes: an eventfd counter, an epoll
//! interest list (keyed by fd number; level-triggered; EPOLLONESHOT honoured, EPOLLET treated as level), and a stream socket
//! end (two 64 KiB pipes crossed — the pipe ring and its reader/writer counts). Sizes come from the VFS through the same
//! helpers `stat`/`fstat` use; truncation goes through the mount table (`MountTable::truncate`), with a rewrite fallback where a
//! backend has no in-place shrink. `flock` is advisory, per open file description, keyed by the VFS path.

use super::fd::{self, Desc, Kind, Pipe, PIPE_CAP};
use super::proc::ProcInfo;
use super::{sys, LinuxProc};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

const ENOENT: i64 = 2;
const EINTR: i64 = 4;
const EIO: i64 = 5;
const EBADF: i64 = 9;
const EAGAIN: i64 = 11;
const EFAULT: i64 = 14;
const EEXIST: i64 = 17;
const EINVAL: i64 = 22;
const EACCES: i64 = 13;
const EFBIG: i64 = 27;
const EPIPE: i64 = 32;
const ENOTSOCK: i64 = 88;
const EOPNOTSUPP: i64 = 95;
const EAFNOSUPPORT: i64 = 97;
const O_CLOEXEC: u64 = 0o2000000;
const MAX_FILE: u64 = 128 << 20;

/// The SELFBUILD2 descriptor kinds (inside `fd::Kind::Ext`).
pub enum Ext {
    EventFd { count: u64, semaphore: bool },
    Epoll { items: Vec<(i32, u32, u64)> },
    Sock { rx: Arc<Pipe>, tx: Arc<Pipe> },
    Dev(super::dev::Dev),
}

impl Drop for Ext {
    fn drop(&mut self) {
        if let Ext::Sock { rx, tx } = self {
            rx.readers.fetch_sub(1, Ordering::AcqRel);
            tx.writers.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// `read` on an Ext descriptor. `Err(sys::RETRY)` = would block, nothing consumed.
pub fn read_ext(x: &mut Ext, cnt: usize, nb: bool) -> Result<Vec<u8>, i64> {
    match x {
        Ext::EventFd { count, semaphore } => {
            if cnt < 8 {
                return Err(-EINVAL);
            }
            if *count == 0 {
                return Err(if nb { -EAGAIN } else { sys::RETRY });
            }
            let v = if *semaphore { 1 } else { *count };
            *count -= v;
            Ok(v.to_le_bytes().to_vec())
        }
        Ext::Epoll { .. } => Err(-EINVAL),
        Ext::Dev(d) => Ok(super::dev::read(*d, cnt)),
        Ext::Sock { rx, .. } => {
            let mut b = fd::lk(&rx.buf);
            let n = cnt.min(b.len());
            if n == 0 {
                if rx.writers.load(Ordering::Acquire) == 0 {
                    return Ok(Vec::new()); // the peer end is closed: EOF
                }
                return Err(if nb { -EAGAIN } else { sys::RETRY });
            }
            Ok(b.drain(..n).collect())
        }
    }
}

/// `write` on an Ext descriptor.
pub fn write_ext(x: &mut Ext, v: &[u8], nb: bool) -> i64 {
    match x {
        Ext::EventFd { count, .. } => {
            if v.len() < 8 {
                return -EINVAL;
            }
            let add = u64::from_le_bytes(v[0..8].try_into().unwrap_or([0; 8]));
            if add == u64::MAX {
                return -EINVAL;
            }
            if *count > u64::MAX - 1 - add {
                return if nb { -EAGAIN } else { sys::RETRY };
            }
            *count += add;
            8
        }
        Ext::Epoll { .. } => -EINVAL,
        Ext::Dev(_) => v.len() as i64,
        Ext::Sock { tx, .. } => {
            tx.push(v, nb)
        }
    }
}

/// poll/epoll readiness bits (POLLIN 1, POLLOUT 4, POLLERR 8, POLLHUP 16 — the same values epoll uses).
pub fn ready(x: &Ext) -> i16 {
    match x {
        Ext::EventFd { count, .. } => (if *count > 0 { 1 } else { 0 }) | (if *count < u64::MAX - 1 { 4 } else { 0 }),
        Ext::Epoll { .. } => 0,
        Ext::Dev(_) => 1 | 4,
        Ext::Sock { rx, tx } => {
            let mut r = 0i16;
            if !fd::lk(&rx.buf).is_empty() {
                r |= 1;
            } else if rx.writers.load(Ordering::Acquire) == 0 {
                r |= 16;
            }
            if tx.readers.load(Ordering::Acquire) == 0 {
                r |= 8;
            } else if fd::lk(&tx.buf).len() < PIPE_CAP {
                r |= 4;
            }
            r
        }
    }
}

/// FIONBIO (SR10791): the ioctls every descriptor answers, whatever it is. `None` = not one of them.
/// FIONBIO is `fcntl(F_SETFL)`'s O_NONBLOCK by another door: the same bit of the open description, so `dup`s share it and F_GETFL
/// shows it. FIOCLEX / FIONCLEX are F_SETFD's close-on-exec. FIONREAD is the bytes a read would find now.
pub fn fd_ioctl(p: &mut LinuxProc, fdn: u64, req: u32, arg: u64) -> Option<i64> {
    const ENOTTY: i64 = 25;
    let Some(d) = sys::get(p, fdn) else { return Some(-EBADF) };
    Some(match req {
        0x5421 => {
            let mut v = [0u8; 4];
            if !p.asp.copy_in(arg, &mut v) {
                return Some(-EFAULT);
            }
            if v == [0; 4] {
                d.flags.fetch_and(!fd::O_NONBLOCK, Ordering::Relaxed);
            } else {
                d.flags.fetch_or(fd::O_NONBLOCK, Ordering::Relaxed);
            }
            0
        }
        0x5450 | 0x5451 => {
            if let Some(Some(e)) = p.fds.get_mut(fdn as usize) {
                e.cloexec = req == 0x5451;
            }
            0
        }
        0x541B => {
            let mut file = None; // the disk is asked when the descriptor's lock is given back (SR10940)
            let mut n = match &*fd::lk(&d.k) {
                Kind::Console => x86_64::instructions::interrupts::without_interrupts(|| fd::STDIN.lock().len()) as u64,
                Kind::PipeR(pp) | Kind::PipeW(pp) => fd::lk(&pp.buf).len() as u64,
                Kind::Ext(Ext::Sock { rx, .. }) => fd::lk(&rx.buf).len() as u64,
                Kind::File { pin, pos, .. } => {
                    file = Some((pin.clone(), *pos));
                    0
                }
                _ => return Some(-ENOTTY),
            };
            if let Some((pin, pos)) = file {
                n = match sys::obj_size(&pin) {
                    Ok(n) => n.saturating_sub(pos),
                    Err(e) => return Some(e),
                };
            }
            if p.asp.copy_out(arg, &(n.min(i32::MAX as u64) as i32).to_le_bytes(), false) { 0 } else { -EFAULT }
        }
        _ => return None,
    })
}

/// `st_mode` of an Ext descriptor: anonymous-inode files read 0600 (no type bits), a socket S_IFSOCK.
pub fn mode(x: &Ext) -> u32 {
    match x {
        Ext::Sock { .. } => 0o140777,
        Ext::Dev(_) => 0o020666,
        _ => 0o600,
    }
}

// ---------------------------------------------------------------------------------------------
// statx
// ---------------------------------------------------------------------------------------------

/// `(mode, size, ino, times)`; times of 0 = the medium keeps none.
pub type Meta = (u32, u64, u64, super::meta::Times);

/// Of an open descriptor.
pub fn fd_meta(p: &LinuxProc, fdn: u64) -> Result<Meta, i64> {
    let none = super::meta::Times::default();
    let d = sys::get(p, fdn).ok_or(-EBADF)?;
    let open = match &*fd::lk(&d.k) {
        Kind::File { pin, .. } => Some((pin.clone(), false)),
        Kind::Dir { pin, .. } => Some((pin.clone(), true)),
        _ => None,
    };
    if let Some((pin, was_dir)) = open {
        // PATHAUTH3 R2.5/R2.14: the open object
        let (dir, size, mtime) = match sys::pin(|| crate::fs::openobj::stat_obj(&pin)) {
            Ok(s) => s,
            Err(crate::fs::vfs::VfsError::NoSuchPath) => (was_dir, 0, None),
            Err(e) => return Err(sys::obj_errno(e)),
        };
        return Ok((super::dev::mode(&pin.path, dir, &p.principal), if dir { 0 } else { size }, crate::fs::openobj::ino(&pin), super::meta::times_of(super::meta::native_id(&pin), mtime)?));
    }
    let k = fd::lk(&d.k);
    Ok(match &*k {
        Kind::Console => (0o020620, 0, 1, none),
        Kind::File { .. } | Kind::Dir { .. } => return Err(-EBADF), // answered above
        Kind::PipeR(pp) | Kind::PipeW(pp) => (0o010600, fd::lk(&pp.buf).len() as u64, 2, none),
        Kind::Ext(x) => (mode(x), 0, 3, none),
    })
}

/// The same of the name `path` at `dirfd`, or with `empty` and no name of `dirfd` itself. `stat` (4), `lstat` (6), `newfstatat` (262)
/// and `statx` (332) all answer from here and `fstat` (5) from [`fd_meta`], so no two of them can tell a file's times apart (SR10807).
pub fn meta_at(p: &LinuxProc, dirfd: i64, path_va: u64, empty: bool) -> Result<Meta, i64> {
    let full = if empty && p.asp.read_cstr(path_va, 2).is_some_and(|s| s.is_empty()) {
        if dirfd as i32 as i64 != sys::AT_FDCWD {
            return fd_meta(p, dirfd as i32 as u32 as u64);
        }
        p.cwd.clone()
    } else {
        sys::resolve(p, dirfd, path_va)?
    };
    let (dir, size, times) = sys::stat_meta(&full, &p.principal)?; // PATHAUTH3 R2.3 (SR10269): one ask, as the program's person
    Ok((super::dev::mode(&full, dir, &p.principal), size, sys::ino_of(&full), times))
}

/// `statx(dirfd, path, flags, mask, buf)` (332) — the `struct statx` std's `fs::metadata` prefers. Answers STATX_BASIC_STATS
/// (`0x7ff`): type+mode, nlink 1, uid/gid 0, ino, size, blocks, and atime/mtime/ctime where the medium keeps them, with nanoseconds on UnaFS.
fn statx(p: &mut LinuxProc, a: [u64; 6]) -> i64 {
    const AT_EMPTY_PATH: u64 = 0x1000;
    let (dirfd, path_va, flags, buf) = (a[0] as i32 as i64, a[1], a[2], a[4]);
    let (mode, size, ino, times) = match meta_at(p, dirfd, path_va, flags & AT_EMPTY_PATH != 0) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let mut s = [0u8; 256];
    s[0..4].copy_from_slice(&0x7ffu32.to_le_bytes()); // stx_mask = STATX_BASIC_STATS
    s[4..8].copy_from_slice(&4096u32.to_le_bytes()); // stx_blksize
    s[16..20].copy_from_slice(&1u32.to_le_bytes()); // stx_nlink
    s[28..30].copy_from_slice(&(mode as u16).to_le_bytes()); // stx_mode
    s[32..40].copy_from_slice(&ino.to_le_bytes());
    s[40..48].copy_from_slice(&size.to_le_bytes());
    s[48..56].copy_from_slice(&size.div_ceil(512).to_le_bytes()); // stx_blocks
    for (off, t) in [64usize, 112, 96].into_iter().zip(times) {
        s[off..off + 8].copy_from_slice(&t.secs.to_le_bytes()); // stx_atime / stx_mtime / stx_ctime
        s[off + 8..off + 12].copy_from_slice(&t.ns.to_le_bytes());
    }
    if p.asp.copy_out(buf, &s, false) { 0 } else { -EFAULT }
}

// ---------------------------------------------------------------------------------------------
// ftruncate / truncate / fallocate
// ---------------------------------------------------------------------------------------------

/// Set the OPEN object `pin` to `len` bytes as its opener (PATHAUTH3 R2.5: by identity, never by path). A file grows by 1 MiB
/// at a time, and a program that is being ended stops between two (F66, SR10523); a growth the disk refuses is taken back.
fn set_len(pin: &crate::fs::openobj::Pin, len: u64) -> i64 {
    use crate::fs::vfs::VfsError;
    if len > MAX_FILE {
        return -EFBIG;
    }
    let _park = crate::fs::diskwait::kept(); // READSIDE10 (SR10256): the wait for a busy device is a sleep
    let cut = |to: u64| sys::pin(|| crate::fs::openobj::truncate_obj(pin, to));
    let mut first = None;
    loop {
        if first.is_some() && crate::fs::diskwait::pause() {
            return -EINTR;
        }
        let now = match sys::obj_size(pin) {
            Ok(n) => n,
            Err(e) => return e,
        };
        let old = *first.get_or_insert(now);
        let next = if now >= len { len } else { len.min(now + STEP) };
        let r = match cut(next) {
            Ok(()) => 0,
            Err(VfsError::Denied) => -EACCES, // PATHAUTH2 (SR10257): the volume refused the person
            Err(VfsError::Unsupported) if next < now => rewrite(pin, next),
            Err(VfsError::Unsupported) => put(pin, now, &alloc::vec![0u8; (next - now) as usize]),
            Err(e) => sys::errno(e, -EIO),
        };
        if r != 0 {
            if now > old && sys::obj_size(pin).is_ok_and(|n| n >= now) {
                let _ = cut(old);
            }
            return r;
        }
        if next == len {
            return 0;
        }
    }
}

const STEP: u64 = 1 << 20;

/// All of `bytes` at `at`, in pieces.
fn put(pin: &crate::fs::openobj::Pin, at: u64, bytes: &[u8]) -> i64 {
    let mut done = 0usize;
    while done < bytes.len() {
        if done > 0 && crate::fs::diskwait::pause() {
            return -EINTR;
        }
        match sys::write_piece(pin, at + done as u64, &bytes[done..]).1 {
            Ok(w) if w > 0 => done += w,
            Err(e) => return sys::errno(e, -EIO),
            _ => return -EIO,
        }
    }
    0
}

/// A shorter file on a backend that cannot shorten one in place: the kept part is read whole and replaces the file in one step
/// (F72, SR10529). Being ended, a refusal or a disk error leaves the old file as it was.
fn rewrite(pin: &crate::fs::openobj::Pin, len: u64) -> i64 {
    use crate::fs::vfs::{ReplaceOpts, ReplaceOutcome, VfsError};
    let mut keep: Vec<u8> = Vec::new();
    if !super::vm::heap_has(len as usize) || keep.try_reserve_exact(len as usize).is_err() {
        return una_abi::ENOMEM; // all of it at once, or none (SR10974)
    }
    while (keep.len() as u64) < len {
        if crate::fs::diskwait::pause() {
            return -EINTR;
        }
        let at = keep.len() as u64;
        match sys::obj_read(pin, at, (len - at).min(STEP) as usize) {
            Ok(v) if v.is_empty() => return -EIO,
            Ok(v) => keep.extend_from_slice(&v),
            Err(e) => return e,
        }
    }
    let r = sys::pin(|| match crate::fs::bootdisk::live_table().replace(&pin.path, &keep, &pin.who, ReplaceOpts::default()).outcome {
        ReplaceOutcome::Replaced => Ok(()),
        ReplaceOutcome::Kept(e) => Err(e),
        ReplaceOutcome::Unsure(_) => Err(VfsError::Backend("io")),
    });
    r.map_or_else(|e| sys::errno(e, -EIO), |_| 0)
}

fn ftruncate(p: &mut LinuxProc, fdn: u64, len: i64) -> i64 {
    if len < 0 {
        return -EINVAL;
    }
    let Some(d) = sys::get(p, fdn) else { return -EBADF };
    let pin = match &*fd::lk(&d.k) {
        Kind::File { pin, write: true, .. } => pin.clone(),
        Kind::File { .. } => return -EINVAL, // not open for writing
        _ => return -EINVAL,
    };
    set_len(&pin, len as u64)
}

fn truncate_path(p: &mut LinuxProc, path_va: u64, len: i64) -> i64 {
    if len < 0 {
        return -EINVAL;
    }
    let full = match sys::resolve(p, sys::AT_FDCWD, path_va) {
        Ok(f) => f,
        Err(e) => return e,
    };
    // PATHAUTH3 R2.3 (SR10269): the caller's own stat (the same answer `stat` gives: no existence oracle), then the
    // object is opened for writing AS the caller (a file it cannot write is refused before any byte is read).
    if let Err(e) = sys::stat_full(&full, &p.principal) {
        return e;
    }
    let pin = match sys::pin(|| crate::fs::openobj::open_obj(&full, false, true, &p.principal)) {
        Ok(x) => x,
        Err(crate::fs::vfs::VfsError::NoSuchPath) => return -ENOENT,
        Err(e) => return sys::errno(e, -EACCES),
    };
    set_len(&pin, len as u64)
}

fn fallocate(p: &mut LinuxProc, fdn: u64, mode: u64, off: i64, len: i64) -> i64 {
    if off < 0 || len <= 0 {
        return -EINVAL;
    }
    if mode == 1 {
        return 0; // FALLOC_FL_KEEP_SIZE: nothing to reserve on these media
    }
    if mode != 0 {
        return -EOPNOTSUPP; // punch-hole / collapse / zero-range
    }
    let Some(end) = (off as u64).checked_add(len as u64) else { return -EFBIG };
    let Some(d) = sys::get(p, fdn) else { return -EBADF };
    let pin = match &*fd::lk(&d.k) {
        Kind::File { pin, write: true, .. } => pin.clone(),
        Kind::File { .. } => return -EBADF,
        _ => return -EINVAL,
    };
    let size = match sys::obj_size(&pin) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if end <= size {
        return 0;
    }
    set_len(&pin, end)
}

// ---------------------------------------------------------------------------------------------
// flock (advisory, per open file description)
// ---------------------------------------------------------------------------------------------

static FLOCKS: crate::sync::Mutex<Vec<(u64, usize, bool)>> = crate::sync::Mutex::new(Vec::new());
static NFLOCK: AtomicUsize = AtomicUsize::new(0);

fn locks<R>(f: impl FnOnce(&mut Vec<(u64, usize, bool)>) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut g = FLOCKS.lock();
        let r = f(&mut g);
        NFLOCK.store(g.len(), Ordering::Release);
        r
    })
}

/// The open file description `owner` is gone (`fd::Desc::drop`): its locks go with it.
pub fn flock_drop(owner: usize) {
    if NFLOCK.load(Ordering::Acquire) == 0 {
        return;
    }
    locks(|v| v.retain(|e| e.1 != owner));
}

pub fn flock_reset() {
    locks(|v| v.clear());
}

fn flock(p: &mut LinuxProc, fdn: u64, op: u64) -> i64 {
    let Some(d) = sys::get(p, fdn) else { return -EBADF };
    let path = match &*fd::lk(&d.k) {
        Kind::File { pin, .. } | Kind::Dir { pin, .. } => crate::fs::openobj::ino(pin), // PATHAUTH3 R2.14 (SR10269): the lock is the object's, not the name's
        _ => return 0, // a pipe/console/socket: nobody else can name it — the lock is trivially granted
    };
    let owner = Arc::as_ptr(&d) as usize;
    let nb = op & 4 != 0;
    match op & !4 {
        8 => {
            locks(|v| v.retain(|e| !(e.1 == owner && e.0 == path)));
            0
        }
        o @ (1 | 2) => {
            let excl = o == 2;
            locks(|v| {
                if v.iter().any(|e| e.0 == path && e.1 != owner && (excl || e.2)) {
                    return if nb { -EAGAIN } else { sys::RETRY }; // EWOULDBLOCK == EAGAIN
                }
                v.retain(|e| !(e.1 == owner && e.0 == path));
                v.push((path, owner, excl));
                0
            })
        }
        _ => -EINVAL,
    }
}

// ---------------------------------------------------------------------------------------------
// eventfd / epoll / socketpair / sendfile
// ---------------------------------------------------------------------------------------------

fn eventfd(p: &mut LinuxProc, init: u64, flags: u64) -> i64 {
    if flags & !(1 | fd::O_NONBLOCK as u64 | O_CLOEXEC) != 0 {
        return -EINVAL;
    }
    let d = Desc::new(Kind::Ext(Ext::EventFd { count: init as u32 as u64, semaphore: flags & 1 != 0 }), (flags as u32) & fd::O_NONBLOCK);
    sys::install(p, d, 0, flags & O_CLOEXEC != 0)
}

fn epoll_create(p: &mut LinuxProc, flags: u64) -> i64 {
    if flags & !O_CLOEXEC != 0 {
        return -EINVAL;
    }
    sys::install(p, Desc::new(Kind::Ext(Ext::Epoll { items: Vec::new() }), 0), 0, flags & O_CLOEXEC != 0)
}

fn epoll_ctl(p: &mut LinuxProc, ep: u64, op: u64, fdn: u64, ev_va: u64) -> i64 {
    let Some(e) = sys::get(p, ep) else { return -EBADF };
    if sys::get(p, fdn).is_none() {
        return -EBADF;
    }
    if ep == fdn {
        return -EINVAL;
    }
    let mut ev = [0u8; 12];
    if op != 2 && !p.asp.copy_in(ev_va, &mut ev) {
        return -EFAULT;
    }
    let events = u32::from_le_bytes(ev[0..4].try_into().unwrap_or([0; 4]));
    let data = u64::from_le_bytes(ev[4..12].try_into().unwrap_or([0; 8]));
    let mut k = fd::lk(&e.k);
    let Kind::Ext(Ext::Epoll { items }) = &mut *k else { return -EINVAL };
    let at = items.iter().position(|it| it.0 == fdn as i32);
    match (op, at) {
        (1, Some(_)) => -EEXIST,
        (1, None) => {
            if items.try_reserve(1).is_err() {
                return una_abi::ENOMEM;
            }
            items.push((fdn as i32, events, data));
            0
        }
        (2, Some(i)) => {
            items.remove(i);
            0
        }
        (3, Some(i)) => {
            items[i] = (fdn as i32, events, data);
            0
        }
        (1..=3, None) => -ENOENT,
        _ => -EINVAL,
    }
}

fn epoll_wait(p: &mut LinuxProc, ep: u64, evs_va: u64, max: i64, timeout_ms: i64) -> i64 {
    const ONESHOT: u32 = 1 << 30;
    if !(1..=1024).contains(&max) {
        return -EINVAL;
    }
    let Some(e) = sys::get(p, ep) else { return -EBADF };
    let items = match &*fd::lk(&e.k) {
        Kind::Ext(Ext::Epoll { items }) => items.clone(),
        _ => return -EINVAL,
    };
    let mut out: Vec<u8> = Vec::new();
    let mut fired: Vec<i32> = Vec::new();
    for (fdn, events, data) in items.iter() {
        if out.len() / 12 >= max as usize {
            break;
        }
        let Some(d) = sys::get(p, *fdn as u64) else { continue }; // closed since: Linux drops it with the description
        if Arc::ptr_eq(&d, &e) {
            continue;
        }
        let rev = sys::poll_ready(&d, (*events & 0xffff) as i16) as u16 as u32;
        if rev != 0 {
            out.extend_from_slice(&rev.to_le_bytes());
            out.extend_from_slice(&data.to_le_bytes());
            if events & ONESHOT != 0 {
                fired.push(*fdn);
            }
        }
    }
    let now = crate::arch::ms();
    if !out.is_empty() || timeout_ms == 0 || p.sleep_until.is_some_and(|t| now >= t) {
        p.sleep_until = None;
        if !fired.is_empty() {
            if let Kind::Ext(Ext::Epoll { items }) = &mut *fd::lk(&e.k) {
                for it in items.iter_mut().filter(|it| fired.contains(&it.0)) {
                    it.1 &= ONESHOT; // disarmed until EPOLL_CTL_MOD
                }
            }
        }
        if !out.is_empty() && !p.asp.copy_out(evs_va, &out, false) {
            return -EFAULT;
        }
        return (out.len() / 12) as i64;
    }
    if timeout_ms > 0 && p.sleep_until.is_none() {
        p.sleep_until = Some(now + timeout_ms as u64);
    }
    sys::RETRY
}

fn socketpair(p: &mut LinuxProc, domain: u64, ty: u64, sv: u64) -> i64 {
    const SOCK_NONBLOCK: u64 = 0o4000;
    if domain != 1 {
        return -EAFNOSUPPORT; // AF_UNIX only
    }
    if !matches!(ty & 0xf, 1 | 2 | 5) {
        return -EINVAL; // SOCK_STREAM / SOCK_DGRAM / SOCK_SEQPACKET (all served as a byte stream)
    }
    if !p.asp.writable_range(sv, 8) {
        return -EFAULT;
    }
    let (Some(ab), Some(ba)) = (p.asp.books.keep(PIPE_CAP).map(Pipe::new), p.asp.books.keep(PIPE_CAP).map(Pipe::new)) else { return una_abi::ENOMEM };
    let fl = if ty & SOCK_NONBLOCK != 0 { fd::O_NONBLOCK } else { 0 };
    let cx = ty & O_CLOEXEC != 0;
    let a = Desc::new(Kind::Ext(Ext::Sock { rx: ba.clone(), tx: ab.clone() }), fl);
    let b = Desc::new(Kind::Ext(Ext::Sock { rx: ab, tx: ba }), fl);
    let fa = sys::install(p, a, 0, cx);
    if fa < 0 {
        return fa;
    }
    let fb = sys::install(p, b, 0, cx);
    if fb < 0 {
        p.fds[fa as usize] = None;
        return fb;
    }
    let mut o = [0u8; 8];
    o[0..4].copy_from_slice(&(fa as i32).to_le_bytes());
    o[4..8].copy_from_slice(&(fb as i32).to_le_bytes());
    p.asp.copy_out(sv, &o, false);
    0
}

fn is_sock(p: &LinuxProc, fdn: u64) -> Result<(), i64> {
    let d = sys::get(p, fdn).ok_or(-EBADF)?;
    let k = fd::lk(&d.k);
    if matches!(&*k, Kind::Ext(Ext::Sock { .. })) { Ok(()) } else { Err(-ENOTSOCK) }
}

/// `sendfile(out, in, offset*, count)` (40): from a regular file's bytes into any writable descriptor.
fn sendfile(p: &mut LinuxProc, out: u64, inp: u64, offp: u64, count: u64) -> i64 {
    let (Some(din), Some(dout)) = (sys::get(p, inp), sys::get(p, out)) else { return -EBADF };
    let cnt = count.min(1 << 20) as usize;
    let mut off = [0u8; 8];
    if offp != 0 && !p.asp.copy_in(offp, &mut off) {
        return -EFAULT;
    }
    let turn = if offp == 0 && !Arc::ptr_eq(&din, &dout) { din.turn() } else { None }; // one descriptor for both: the write takes the turn
    if offp == 0 && turn.is_none() && !Arc::ptr_eq(&din, &dout) {
        return if matches!(&*fd::lk(&din.k), Kind::File { .. }) { sys::RETRY } else { -EINVAL };
    }
    let (pin, start) = match &*fd::lk(&din.k) {
        Kind::File { pin, pos, read: true, .. } => (pin.clone(), if offp != 0 { u64::from_le_bytes(off) } else { *pos }),
        Kind::File { .. } => return -EBADF,
        _ => return -EINVAL,
    };
    let chunk = match sys::read_pieces(&pin, start, cnt) {
        Ok(v) => v, // SELFBUILD3: from the VFS, not a slurped copy
        Err(e) => return e,
    };
    if chunk.is_empty() {
        return 0;
    }
    let rc = sys::write_desc(&dout, &chunk, None, &p.principal);
    if rc > 0 {
        let next = start + rc as u64;
        if offp != 0 {
            let _ = p.asp.copy_out(offp, &next.to_le_bytes(), false);
        } else if let Kind::File { pos, .. } = &mut *fd::lk(&din.k) {
            *pos = next;
        }
    }
    rc
}

/// The SELFBUILD2 M2 table. `None` = not answered here either (the caller notes `-ENOSYS`).
pub fn handle(p: &mut LinuxProc, info: &Arc<ProcInfo>, nr: u64, a: [u64; 6]) -> Option<i64> {
    let _ = info;
    Some(match nr {
        332 => statx(p, a),
        77 => ftruncate(p, a[0], a[1] as i64),
        76 => truncate_path(p, a[0], a[1] as i64),
        285 => fallocate(p, a[0], a[1], a[2] as i64, a[3] as i64),
        73 => flock(p, a[0], a[1]),
        290 => eventfd(p, a[0], a[1]),
        284 => eventfd(p, a[0], 0),
        291 => epoll_create(p, a[0]),
        213 => {
            if (a[0] as i32) <= 0 { -EINVAL } else { epoll_create(p, 0) }
        }
        233 => epoll_ctl(p, a[0], a[1], a[2], a[3]),
        232 | 281 => epoll_wait(p, a[0], a[1], a[2] as i32 as i64, a[3] as i32 as i64),
        53 => socketpair(p, a[0], a[1], a[3]),
        44 => match is_sock(p, a[0]) {
            Ok(()) => sys::do_write(p, a[0], a[1], a[2], None),
            Err(e) => e,
        },
        45 => match is_sock(p, a[0]) {
            Ok(()) => {
                let r = sys::do_read(p, a[0], a[1], a[2], None);
                if r >= 0 && a[5] != 0 {
                    let _ = p.asp.copy_out(a[5], &0u32.to_le_bytes(), false); // *addrlen = 0: an unnamed peer
                }
                r
            }
            Err(e) => e,
        },
        40 => sendfile(p, a[0], a[1], a[2], a[3]),
        _ => return super::meta::handle(p, nr, a), // SELFBUILD7: utimensat, linkat, statfs, getrandom
    })
}
