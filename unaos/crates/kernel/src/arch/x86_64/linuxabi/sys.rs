// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! LINUXABI M2 + LINUXABI2 — the Linux x86_64 syscall table.
//!
//! Every user pointer goes through `AddrSpace::copy_in`/`copy_out` (software page-table walk, no kernel deref of a user VA).
//! [`handle`] is a NON-BLOCKING try-op: `RETRY` means "would block, nothing was consumed" and `dispatch` re-runs it after a yield.
//! Files are read through the VFS per call (SELFBUILD3; they were slurped whole at `open`); writes go THROUGH the mount table, only under the session's `/home/<user>/`.
//! Unknown numbers answer `-ENOSYS` with a once-per-number `[linuxabi] enosys nr=` line.

use super::fd::{self, Desc, FdEnt, Kind, O_APPEND, PIPE_CAP};
use super::proc::{self, ProcInfo};
use super::LinuxProc; // SELFBUILD3: the memory syscalls (and their constants) moved to vm.rs
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

/// `handle` result meaning "would block — nothing consumed, call me again after a yield".
pub const RETRY: i64 = i64::MIN;
const ENOENT: i64 = 2;
const EINTR: i64 = 4;
const EIO: i64 = 5;
const EBADF: i64 = 9;
const EAGAIN: i64 = 11;
const EACCES: i64 = 13;
const EFAULT: i64 = 14;
const EEXIST: i64 = 17;
const ENOTDIR: i64 = 20;
const EISDIR: i64 = 21;
const EINVAL: i64 = 22;
const EMFILE: i64 = 24;
const ENOTTY: i64 = 25;
const EOPNOTSUPP: i64 = 95;
const ESPIPE: i64 = 29;
const EPIPE: i64 = 32;
const ENOSYS: i64 = 38;
const ENOTEMPTY: i64 = 39;
pub const AT_FDCWD: i64 = -100;
const AT_EMPTY_PATH: u64 = 0x1000;
const AT_REMOVEDIR: u64 = 0x200;
const O_CREAT: u64 = 0o100;
const O_EXCL: u64 = 0o200;
const O_TRUNC: u64 = 0o1000;
const O_DIRECTORY: u64 = 0o200000;
const O_CLOEXEC: u64 = 0o2000000;
const MAX_FD: usize = 256;

pub fn get(p: &LinuxProc, fd: u64) -> Option<Arc<Desc>> {
    p.fds.get(fd as usize).and_then(|s| s.as_ref()).map(|e| e.d.clone())
}

pub fn install(p: &mut LinuxProc, d: Arc<Desc>, min: usize, cloexec: bool) -> i64 {
    let mut i = min;
    while i < MAX_FD {
        if i >= p.fds.len() {
            p.fds.resize(i + 1, None);
        }
        if p.fds[i].is_none() {
            p.fds[i] = Some(FdEnt { d, cloexec });
            return i as i64;
        }
        i += 1;
    }
    -EMFILE
}

// ---- namespace helpers (DIRNS: the mount table) ----

/// Where a Linux program's own files go by default (the fixtures' outputs): the session user's `/home/<user>/`, or with
/// no session the public scratch `/var/tmp/linux/` (PATHAUTH2, SR10257: with no session a program has no home authority;
/// the kernel lays the scratch folder, row-less, under the row-less `/var/tmp`).
pub fn home_prefix() -> String {
    #[cfg(feature = "login")]
    {
        let mut b = [0u8; crate::fs::users::NAME_MAX];
        if let Some(n) = crate::fs::users::whoami(&mut b) {
            if let Ok(name) = core::str::from_utf8(&b[..n]) {
                return alloc::format!("/home/{}/", name);
            }
        }
    }
    let mt = crate::fs::bootdisk::live_table();
    // PATHAUTH3 R2.1 (SR10269): on a native root the boot step owns the scratch trees (their `scratch` rows); this
    // makes nothing there. Absent: said once, and the program's own writes under it are refused by the volume.
    if mt.volume_name("/").is_ok_and(|v| v == "native") {
        if mt.stat(crate::fs::pathauth::SCRATCH_LINUX).is_err() {
            use core::sync::atomic::{AtomicBool, Ordering};
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::AcqRel) {
                serial_println!("[linuxabi] refused reason=no-scratch (the boot step did not make {})", crate::fs::pathauth::SCRATCH_LINUX);
            }
        }
        return String::from("/var/tmp/linux/");
    }
    for d in ["/var", pathauth_core::PUBLIC_SCRATCH, "/var/tmp/linux"] {
        if mt.stat(d).is_err() {
            let _ = mt.create(d, crate::fs::vfs::NodeKind::Dir, crate::fs::vfs::KERNEL_PRINCIPAL);
        }
    }
    String::from("/var/tmp/linux/")
}

/// PATHAUTH3 R1a (SR10269): read ONCE, by `run_inner`, to capture `LinuxProc::principal`; no door calls it.
/// PATHAUTH2 (SR10257): the principal a Linux program acts as — the person who runs it (the session's
/// `user:<name>#<uid>`), `anon` with no session. Every file operation below goes through the volume's ACL as it, the
/// same authorization a native app of that user gets (the lexical `may_write` fence, which wrote as the KERNEL under
/// the session home, or under all of `/home/` with no session, is gone).
pub fn who() -> String {
    // PATHAUTH3 (SR10257): an unstamped root refuses every write of this program in `MountTable`'s path wall.
    crate::fs::pathauth::session_principal().unwrap_or_else(|| String::from("anon"))
}

fn acl_errno(e: crate::fs::vfs::VfsError) -> i64 {
    match e {
        crate::fs::vfs::VfsError::NoSuchPath => -ENOENT,
        crate::fs::vfs::VfsError::Backend("exists") => -EEXIST,
        crate::fs::vfs::VfsError::Backend(crate::fs::vfs::BUSY) => -EAGAIN, // SR10299: the disk stayed busy past the wait
        crate::fs::vfs::VfsError::Backend("nospace") => una_abi::ENOSPC, // UNAFSPERMIT (SR10262): a full volume by name
        crate::fs::vfs::VfsError::Backend("io" | "gone" | "unafs-read" | "unafs-mount" | "unafs-damaged") => -EIO, // LNXZEROPAGE (SR10336): the disk's error is not "permission denied"
        _ => -EACCES,
    }
}

fn join(base: &str, rel: &str) -> String {
    if rel.starts_with('/') {
        return String::from(rel);
    }
    let mut c = String::from(base);
    if !c.ends_with('/') {
        c.push('/');
    }
    c.push_str(rel);
    c
}

/// Resolve a user path string (NUL-terminated at `va`) against cwd / a directory fd, lexically normalised.
pub fn resolve(p: &LinuxProc, dirfd: i64, va: u64) -> Result<String, i64> {
    let Some(raw) = p.asp.read_cstr(va, 4096) else { return Err(-EFAULT) };
    let Ok(path) = core::str::from_utf8(&raw) else { return Err(-EINVAL) };
    if path.is_empty() {
        return Err(-ENOENT);
    }
    let dirfd = dirfd as i32 as i64; // an `int`: busybox's cp passes AT_FDCWD with the upper half clear (SR10801)
    let base = if path.starts_with('/') || dirfd == AT_FDCWD {
        p.cwd.clone()
    } else {
        match get(p, dirfd as u64) {
            Some(d) => match { let k = fd::lk(&d.k); if let Kind::Dir { pin, .. } = &*k { Some(pin.clone()) } else { None } } {
                Some(pin) => crate::fs::openobj::current_path(&pin).map_err(|_| -ENOENT)?, // PATHAUTH3 R2.14: where the opened directory is now
                _ => return Err(-ENOTDIR),
            },
            None => return Err(-EBADF),
        }
    };
    let full = crate::shell::vfs_path(&join(&base, path));
    super::calls::path(&full);
    Ok(full)
}

/// [`resolve`] of a name the kernel read itself.
pub fn resolve_str(p: &LinuxProc, path: &str) -> String {
    crate::shell::vfs_path(&join(&p.cwd, path))
}

pub(super) fn mount_ancestor(mt: &crate::fs::vfs::MountTable, path: &str) -> bool {
    let pre = if path.ends_with('/') { String::from(path) } else { alloc::format!("{}/", path) };
    mt.prefixes().iter().any(|x| x.starts_with(pre.as_str()))
}

/// One VFS call, repeated while the volume is busy: [`crate::fs::diskwait::run`], the ONE wait (SR10299, LNXZEROPAGE SR10336): it
/// sleeps, a kill ends it, and all the waits of one system call share its bound. Each ask makes a NEW mount table: a table
/// keeps what it found when it was made.
pub fn vfs<T>(mut f: impl FnMut(&crate::fs::vfs::MountTable) -> Result<T, crate::fs::vfs::VfsError>) -> Result<T, crate::fs::vfs::VfsError> {
    crate::fs::diskwait::run(|| f(&crate::fs::bootdisk::live_table()))
}

/// [`vfs`] for a step on an open object (`fs::openobj`), which finds its own volume.
pub fn pin<T>(f: impl FnMut() -> Result<T, crate::fs::vfs::VfsError>) -> Result<T, crate::fs::vfs::VfsError> {
    crate::fs::diskwait::run(f)
}

/// A look by path as the program's person: a volume that failed is not a refusal (SR10299).
fn seen_errno(e: crate::fs::vfs::VfsError) -> i64 {
    if matches!(e, crate::fs::vfs::VfsError::Backend(_)) { look_errno(e) } else { acl_errno(e) }
}

/// The errno of a VFS refusal: busy is `-EAGAIN`, whatever the call; every other one is `other`.
pub fn errno(e: crate::fs::vfs::VfsError, other: i64) -> i64 {
    match e {
        crate::fs::vfs::VfsError::Backend(crate::fs::vfs::BUSY) => -EAGAIN,
        crate::fs::vfs::VfsError::Backend(crate::fs::vfs::IN_USE) => una_abi::EBUSY, // the file a rename would replace is open somewhere
        crate::fs::vfs::VfsError::Backend("nospace") => una_abi::ENOSPC, // UNAFSPERMIT (SR10262): a full volume by name
        _ => other,
    }
}

/// The errno of a refused LOOKUP: a backend that failed did not say the name is absent.
pub fn look_errno(e: crate::fs::vfs::VfsError) -> i64 {
    let other = if matches!(e, crate::fs::vfs::VfsError::Backend(_)) { -EIO } else { -ENOENT };
    errno(e, other)
}

/// LISTBUSY (SR10792): [`crate::fs::pathauth::hide_absent`], waiting for a busy disk. It says -EACCES when the nearest folder
/// that exists could not be read, busy or refused: only a refusal that stands when asked again is one.
pub fn hide(path: &str, who: &str, e: i64) -> i64 {
    use crate::fs::vfs::{is_busy, VfsError, BUSY};
    vfs(|mt| match crate::fs::pathauth::hide_absent(mt, path, who, e) {
        n if n == e => Ok(n),
        n => match mt.open_read(pathauth_core::nearest_existing(path, |p| mt.stat(p).is_ok()), who) {
            Err(b) if n != -EAGAIN && !is_busy(&b) => Ok(n),
            _ => Err(VfsError::Backend(BUSY)),
        },
    })
    .unwrap_or(-EAGAIN)
}

/// `(is_dir, size)`.
pub fn stat_full(path: &str, who: &str) -> Result<(bool, u64), i64> {
    stat_meta(path, who).map(|(d, s, _)| (d, s))
}

/// PATHAUTH3 R2.3 (SR10269): `stat_full` with the times (0 = none) — one ask, as the program's person.
pub fn stat_meta(path: &str, who: &str) -> super::names::Seen {
    if super::dev::at(path).is_some() {
        return Ok((false, 0, Default::default())); // SR10800
    }
    super::names::of(path, who, || ask_meta(path, who)) // SELFBUILD7 (SR10795)
}

pub(super) fn ask_meta(path: &str, who: &str) -> super::names::Seen {
    use crate::fs::vfs::NodeKind;
    #[cfg(feature = "witness")]
    ASKS.fetch_add(1, Ordering::Relaxed);
    let mt = crate::fs::bootdisk::live_table();
    match vfs(|mt| mt.open_read(path, who)) { // PATHAUTH2 (SR10257): as the program's person; no ENOENT oracle on another home
        Ok(s) => {
            let native = s.id.filter(|_| super::names::native(path));
            Ok((matches!(s.kind, NodeKind::Dir), s.size, super::meta::times_of(native, s.mtime)?))
        }
        Err(_) if path == "/" || mount_ancestor(&mt, path) => Ok((true, 0, Default::default())),
        Err(e) => Err(hide(path, who, seen_errno(e))),
    }
}

/// The entries `es` of `dir` that `who` may read (PATHAUTH3 R2.7, as `MountTable::list_as`), each asked for by itself and each wait
/// for a busy disk its own. `list_as` begins again at the first name when one of them meets a busy disk; a compiler's library
/// folder takes 1.5 s to ask about, so beside another reader it never came to its end and `open` said -EAGAIN after 30 s
/// (LISTBUSY, SR10808). An answer is kept as `stat`'s is (`names.rs`): it is the same question.
///
/// While the kernel heap is low the listing is refused.
fn show(dir: &str, who: &str, name: String, is_dir: bool, v: &mut Vec<(String, bool)>, hidden: &mut u32) -> Result<(), i64> {
    if v.len() % 256 == 0 && super::vm::heap_low() {
        return Err(una_abi::ENOMEM);
    }
    if who != crate::fs::vfs::KERNEL_PRINCIPAL && name != "." && name != ".." {
        match stat_meta(&alloc::format!("{}/{}", dir.trim_end_matches('/'), name), who) {
            Ok(_) => {}
            Err(n) if n == -EAGAIN || n == -EIO => return Err(n), // never a short listing
            Err(_) => {
                *hidden += 1;
                return Ok(());
            }
        }
        if let Some(i) = super::proc::cur_info() {
            i.wait_t0.store(0, Ordering::Release); // an entry answered is a step: the next one's wait begins anew
        }
    }
    v.push((name, is_dir));
    Ok(())
}

/// The names of the folder `path` that `who` may see, into `v`. The volume gives a small folder in one piece, and any other in windows
/// (SR11022): `folder.rs`. A folder whose volume does not say how long it is counts as large. `Err((n, e))`: the errno, and the volume's
/// own answer when it was that.
fn entries(path: &str, who: &str, v: &mut Vec<(String, bool)>) -> Result<(), (i64, Option<crate::fs::vfs::VfsError>)> {
    use crate::fs::vfs::{NodeKind, VfsError, KERNEL_PRINCIPAL};
    const SMALL: u64 = 64 << 10;
    let _quiet = crate::fs::pathauth::QuietDoubts::hold();
    let (had, mut hidden) = (v.len(), 0);
    // PATHAUTH2 (SR10257): as the program's person, at every ask.
    let open = |mt: &crate::fs::vfs::MountTable| match mt.open_read(path, who)? {
        s if s.kind == NodeKind::Dir => Ok(s.size),
        _ => Err(VfsError::NotADirectory),
    };
    let whole = vfs(|mt| if (1..=SMALL).contains(&open(mt)?) { mt.read_dir(path).map(Some) } else { Ok(None) }).map_err(|e| (0, Some(e)))?;
    if let Some(es) = whole {
        for e in es {
            show(path, who, e.name, matches!(e.kind, NodeKind::Dir), v, &mut hidden).map_err(|n| (n, None))?;
        }
    } else {
        let mut tries = 0;
        while !super::folder::read(
            una_abi::PATH_IO_MAX,
            |at, most| vfs(|mt| open(mt).and_then(|_| mt.list_window_as(path, KERNEL_PRINCIPAL, at, most))).map_err(|e| if matches!(e, VfsError::Backend("nomem")) { (una_abi::ENOMEM, None) } else { (0, Some(e)) }),
            |name, is_dir| show(path, who, String::from(name), is_dir, v, &mut hidden).map_err(|n| (n, None)),
        )? {
            v.truncate(had);
            hidden = 0;
            tries += 1;
            if tries == 8 {
                return Err((-EAGAIN, None)); // it changes all the time: never a short listing
            }
        }
    }
    if hidden != 0 {
        serial_println!("[pathauth] list filtered path={} hidden={} principal={}", path, hidden, who);
    }
    Ok(())
}

/// `tests listbusy`: the asks about names made so far.
#[cfg(feature = "witness")]
pub static ASKS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// A directory listing: `.`, `..`, the backend's entries, and the first components of deeper mount prefixes.
pub fn list_dir(path: &str, who: &str) -> Result<Vec<(String, bool)>, i64> {
    use crate::fs::vfs::NodeKind;
    let mt = crate::fs::bootdisk::live_table();
    let mut v: Vec<(String, bool)> = Vec::new();
    v.push((String::from("."), true));
    v.push((String::from(".."), true));
    let had = v.len();
    match entries(path, who, &mut v) {
        Ok(()) => {}
        // LNXZEROPAGE (SR10336): a folder the disk did not give is not an empty one, and never a short listing
        Err((_, Some(e))) if !crate::fs::vfs::is_disk(&e) && (path == "/" || mount_ancestor(&mt, path)) => v.truncate(had),
        Err((_, Some(e))) => return Err(seen_errno(e)),
        Err((n, None)) => return Err(n),
    }
    let pre = if path.ends_with('/') { String::from(path) } else { alloc::format!("{}/", path) };
    for x in mt.prefixes() {
        if x.len() > pre.len() && x.starts_with(pre.as_str()) {
            let comp = x[pre.len()..].split('/').next().unwrap_or("");
            if !comp.is_empty() && !v.iter().any(|(n, _)| n.eq_ignore_ascii_case(comp)) {
                v.push((String::from(comp), true));
            }
        }
    }
    Ok(v)
}

/// PATHAUTH3 R2.5 (SR10269): the OPEN object's current size, by its pin, never its path; 0 if the object is gone. SR10299,
/// LNXZEROPAGE (SR10336): a volume that did not answer is an errno, never size 0 (an append at 0 overwrites the file's head).
pub fn obj_size(pin_: &crate::fs::openobj::Pin) -> Result<u64, i64> {
    match pin(|| crate::fs::openobj::stat_obj(pin_)) {
        Ok(s) => Ok(s.1),
        Err(e) => match look_errno(e) {
            n if n == -ENOENT => Ok(0),
            n => Err(n),
        },
    }
}

/// LNXZEROPAGE (SR10336): the errno of a failed read or write of an open object.
pub(super) fn obj_errno(e: crate::fs::vfs::VfsError) -> i64 {
    match e {
        crate::fs::vfs::VfsError::NoSuchPath => -ENOENT,
        e => errno(e, -EIO),
    }
}

/// PATHAUTH3 R2.5 (SR10269): `cnt` bytes of the OPEN object at `off` (short at EOF; `-EIO` on a backend failure,
/// `-ENOENT` when the object is gone, `-EAGAIN` on a volume busy past the wait). Empty means end of file and nothing else.
pub fn obj_read(pin_: &crate::fs::openobj::Pin, off: u64, cnt: usize) -> Result<Vec<u8>, i64> {
    if cnt == 0 {
        return Ok(Vec::new());
    }
    match pin(|| crate::fs::openobj::read_obj(pin_, off, cnt)) {
        Ok(v) if v.is_empty() => match obj_size(pin_)? {
            size if off < size => Err(-EIO),
            _ => Ok(v),
        },
        Ok(v) => Ok(v),
        Err(crate::fs::vfs::VfsError::NoSuchPath) => Err(-ENOENT),
        Err(e) => Err(errno(e, -EIO)),
    }
}

/// PATHAUTH3 R2.5 (SR10269): bind the object at `full` for the captured principal (read; write too when `write`).
fn open_pin(full: &str, write: bool, who: &str) -> Result<crate::fs::openobj::ObjRef, i64> {
    pin(|| crate::fs::openobj::open_obj(full, true, write, who)).map_err(acl_errno)
}

fn do_open(p: &mut LinuxProc, dirfd: i64, path_va: u64, flags: u64, _mode: u64) -> i64 {
    use crate::fs::vfs::NodeKind;
    let who = p.principal.clone(); // PATHAUTH3 R1a (SR10269): the captured principal
    let full = match resolve(p, dirfd, path_va) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let acc = flags & 3;
    let want_write = acc != 0 || flags & O_TRUNC != 0;
    let _park = (want_write || flags & O_CREAT != 0).then(crate::fs::diskwait::kept); // READSIDE10: this open may change the volume
    let fl = (flags as u32) & (fd::O_NONBLOCK | O_APPEND | fd::O_SYNC);
    let cloexec = flags & O_CLOEXEC != 0;
    if let Some(d) = super::dev::at(&full) {
        return install(p, Desc::new(Kind::Ext(super::sys3::Ext::Dev(d)), fl), 0, cloexec); // SR10800
    }
    match stat_full(&full, &p.principal) {
        Ok((true, _)) => {
            if flags & O_CREAT != 0 && flags & O_EXCL != 0 {
                return -EEXIST; // SR10804
            }
            if want_write {
                return -EISDIR;
            }
            if super::vm::heap_low() {
                return una_abi::ENOMEM;
            }
            // One list at a time: it is on the program's books only when it is there and its size is known (SR10974).
            let _turn = match super::folder::Turn::wait() {
                Ok(t) => t,
                Err(n) => return n,
            };
            let ents = match list_dir(&full, &who) {
                Ok(e) => e,
                Err(e) => return e,
            };
            let bytes = ents.capacity() * core::mem::size_of::<(String, bool)>() + ents.iter().map(|(n, _)| n.capacity()).sum::<usize>();
            let Some(kept) = p.asp.books.keep(bytes) else { return una_abi::ENOMEM };
            // PATHAUTH3 R2.14 (SR10269): the directory object, pinned (a mount point's synthetic ancestor keeps its path).
            let pin = match pin(|| crate::fs::openobj::open_obj(&full, true, false, &who)) {
                Ok(x) => x,
                Err(e) if crate::fs::vfs::is_disk(&e) => return acl_errno(e), // LNXZEROPAGE (SR10336)
                Err(_) => crate::fs::openobj::path_pin(&full, &who),
            };
            install(p, Desc::new(Kind::Dir { path: full, ents, pos: 0, pin, kept }, fl), 0, cloexec)
        }
        Ok((false, _)) => {
            if flags & O_CREAT != 0 && flags & O_EXCL != 0 {
                return -EEXIST;
            }
            if flags & O_DIRECTORY != 0 {
                return -ENOTDIR;
            }
            if want_write && let Err(e) = crate::fs::diskwait::run(|| crate::fs::bootdisk::live_table().authorize_write(&full, &who, pathauth_core::Want::Modify)) {
                return if crate::fs::vfs::is_busy(&e) { -EAGAIN } else { -EACCES }; // PATHAUTH2 (SR10257): the volume's ACL as the person
            }
            if flags & O_TRUNC != 0 && want_write {
                // PATHAUTH2 (SR10257): truncate IN PLACE as the person (an unlink + create as the kernel dropped the
                // file's owner and grants rows and made a public kernel-owned file). UNLINKRING-SAVE (SR10262): so the file's versions stay; this is the open's one version.
                if let Err(e) = vfs(|mt| mt.truncate_by_program(&full, 0, &who, &AtomicBool::new(false))) {
                    return acl_errno(e);
                }
            } // SELFBUILD3: no slurp — read/pread/mmap go to the VFS (and the block cache under it) per call
            let pin = match pin(|| crate::fs::openobj::open_obj(&full, acc != 1, acc != 0, &who)).map_err(acl_errno) {
                Ok(x) => x,
                Err(e) => return e,
            };
            pin.saved.store(flags & O_TRUNC != 0, Ordering::Release);
            install(p, Desc::new(Kind::File { path: full, pos: 0, read: acc != 1, write: acc != 0, pin }, fl), 0, cloexec)
        }
        Err(e) => {
            if e == -EACCES { crate::fs::bootdisk::live_table().say_doubt_at(&full, &who); }
            if flags & O_CREAT == 0 || e != -ENOENT { // SR10299: nothing is created over a name the volume did not answer for
                return e;
            }
            if super::dev::ours(&full) {
                return -EACCES; // SR10807
            }
            if let Err(e) = vfs(|mt| mt.create(&full, NodeKind::File, &who)) {
                return acl_errno(e); // PATHAUTH2 (SR10257): created AS the person (it carries their row)
            }
            let pin = match pin(|| crate::fs::openobj::open_obj(&full, acc != 1, acc != 0, &who)).map_err(acl_errno) {
                Ok(x) => x,
                Err(e) => return e,
            };
            install(p, Desc::new(Kind::File { path: full, pos: 0, read: acc != 1, write: acc != 0, pin }, fl), 0, cloexec)
        }
    }
}

fn put_stat(p: &LinuxProc, buf: u64, mode: u32, size: u64, ino: u64, times: super::meta::Times) -> i64 {
    let mut s = [0u8; 144];
    s[8..16].copy_from_slice(&ino.to_le_bytes());
    s[16..24].copy_from_slice(&1u64.to_le_bytes()); // st_nlink
    s[24..28].copy_from_slice(&mode.to_le_bytes()); // st_uid / st_gid stay 0 = root
    s[48..56].copy_from_slice(&size.to_le_bytes());
    s[56..64].copy_from_slice(&4096u64.to_le_bytes()); // st_blksize
    s[64..72].copy_from_slice(&size.div_ceil(512).to_le_bytes()); // st_blocks
    for (at, t) in [72usize, 88, 104].into_iter().zip(times) {
        s[at..at + 8].copy_from_slice(&t.secs.to_le_bytes()); // st_atim / st_mtim / st_ctim (SR10806)
        s[at + 8..at + 16].copy_from_slice(&(t.ns as u64).to_le_bytes());
    }
    if p.asp.copy_out(buf, &s, false) { 0 } else { -EFAULT }
}

pub fn ino_of(path: &str) -> u64 {
    crate::fs::openobj::ino_at(path) // PATHAUTH3 R2.14 (SR10269): the object's identity, the number fstat gives its pin
}

/// `stat`, `lstat`, `fstat` and `newfstatat` are this one answer (SR10807).
fn stat_out(p: &LinuxProc, m: Result<super::sys3::Meta, i64>, buf: u64) -> i64 {
    match m {
        Ok((mode, size, ino, times)) => put_stat(p, buf, mode, size, ino, times),
        Err(e) => e,
    }
}

/// The bytes printed: all, or fewer when the task is being ended (F66). A piece ends between two characters.
fn console_out(v: &[u8]) -> usize {
    let mut at = 0usize;
    while at < v.len() && !(if at > 0 { crate::fs::diskwait::pause() } else { super::dying() }) {
        let mut end = v.len().min(at + 4096);
        while end < v.len() && v[end] & 0xC0 == 0x80 && end > at + 4092 {
            end -= 1;
        }
        for part in v[at..end].utf8_chunks() { // SR10931: no copy of it on the heap
            serial_print!("{}{}", part.valid(), if part.invalid().is_empty() { "" } else { "\u{FFFD}" });
        }
        fd::out_push(&v[at..end]);
        at = end;
    }
    at
}

/// The file's place; with `to`, set to it.
fn place(d: &Desc, to: Option<u64>) -> u64 {
    match &mut *fd::lk(&d.k) {
        Kind::File { pos, .. } => {
            *pos = to.unwrap_or(*pos);
            *pos
        }
        _ => 0,
    }
}

/// The longest `write` of a file, in microseconds, and whether the core is kept between its pieces (`tests writeyield`).
pub static WRITE_MAX_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
pub static WRITE_WHOLE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The longest piece of a write to a file in microseconds, and how many were written since boot (`tests writeyield`).
pub static PIECE_MAX_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
pub static PIECES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Write one piece of `v` at `at` of the open object, as its opener: how much of it is written. A piece is a commit. Smaller ones did not keep
/// the core free (one of 16 KiB took 69 ms by itself) and cost three times the time (SR10885).
pub fn write_piece(pin: &crate::fs::openobj::Pin, at: u64, v: &[u8]) -> (usize, Result<usize, crate::fs::vfs::VfsError>) {
    let n = v.len().min(WRITE_PIECE);
    let t0 = crate::hidstall::now_us();
    let r = crate::fs::diskwait::run(|| crate::fs::openobj::write_obj(pin, at, &v[..n]));
    PIECE_MAX_US.fetch_max(crate::hidstall::now_us().saturating_sub(t0), Ordering::Relaxed);
    PIECES.fetch_add(1, Ordering::Relaxed);
    (n, r)
}

/// A Linux program has had the core this long: its next step gives the others a turn ([`breathe`]).
const SLICE_US: u64 = 10_000;

/// At the end of a program's call, and before each disk command of its commit's write phase: a long slice ends here (SR10885). Calls run with
/// interrupts off, so the timer sees a program only between two of them, once for each, and its quantum lasted as long as four calls did,
/// however slow the disk. This says when a slice may end; it is no bound: one hold of the volume's lock, one run of blocks (512 KiB) and the
/// commit's read-back pass still go through whole. In the write phase the commit ticket is held, and with it the process's lock and the
/// descriptor's turn: who waits for them gives the core up, and `diskwait::pause` keeps the task from being ended with them.
pub fn breathe() {
    if crate::arch::sched::slice_us() >= SLICE_US && crate::arch::sched::current_name() == Some(super::TASK_NAME) {
        between();
    }
}

/// Between two pieces of a long read or write, with no descriptor's lock held: the core's other tasks run (SR10885). `true` = the program
/// is being ended. No interrupt is taken on this stack: the scheduler's loop takes what is due before it looks who may run.
fn between() -> bool {
    if WRITE_WHOLE.load(Ordering::Relaxed) {
        return crate::arch::sched::current_kill_armed();
    }
    #[cfg(feature = "witness")]
    super::spans::irq_end();
    let ended = crate::fs::diskwait::pause();
    #[cfg(feature = "witness")]
    if !x86_64::instructions::interrupts::are_enabled() {
        super::spans::irq_begin();
    }
    ended
}

/// [`obj_read`], a piece at a time.
pub fn read_pieces(pin: &crate::fs::openobj::Pin, at: u64, cnt: usize) -> Result<Vec<u8>, i64> {
    let mut v = obj_read(pin, at, cnt.min(WRITE_PIECE))?;
    while v.len() < cnt && v.len() % WRITE_PIECE == 0 && !v.is_empty() && !between() {
        match obj_read(pin, at + v.len() as u64, (cnt - v.len()).min(WRITE_PIECE)) {
            Ok(more) if !more.is_empty() => v.extend_from_slice(&more),
            _ => break, // what was read is the answer
        }
    }
    Ok(v)
}

/// How much of `cnt` bytes one call carries through the kernel heap: less while the heap is low. A short answer is a right one (SR10936).
fn at_once(cnt: usize) -> usize {
    if super::vm::heap_low() { cnt.min(64 << 10) } else { cnt }
}

pub fn do_read(p: &mut LinuxProc, fd: u64, buf: u64, cnt: u64, off: Option<u64>) -> i64 {
    let Some(d) = get(p, fd) else { return -EBADF };
    let cnt = cnt.min(1 << 20) as usize;
    if cnt == 0 {
        return 0;
    }
    if !p.asp.writable_range(buf, cnt) {
        return -EFAULT; // validated BEFORE a pipe/stdin read consumes anything
    }
    let cnt = at_once(cnt);
    let nb = d.nonblock();
    let file = match &*fd::lk(&d.k) {
        Kind::File { read: false, .. } => return -EBADF,
        Kind::File { pin, .. } => Some(pin.clone()),
        Kind::Console => {
            if super::proc::cur_info().is_some_and(|me| !super::job::may_read(&me)) {
                return -EIO; // another group has the keys (SR11056)
            }
            None
        }
        _ => None,
    };
    let data: Vec<u8> = if let Some(pin) = file {
        let turn = if off.is_none() { d.turn() } else { None };
        if off.is_none() && turn.is_none() {
            return RETRY;
        }
        let at = off.unwrap_or_else(|| place(&d, None));
        let v = match read_pieces(&pin, at, cnt) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if off.is_none() {
            place(&d, Some(at + v.len() as u64));
        }
        v
    } else {
        let mut k = fd::lk(&d.k);
        match &mut *k {
            Kind::Console => {
                let v = fd::stdin_take_line(cnt);
                if v.is_empty() {
                    if fd::stdin_eof_take() {
                        return 0; // LINUXABI3 M5: Ctrl-D in the `linux` verb
                    }
                    if super::tty::now().at_once() {
                        return 0; // VMIN 0
                    }
                    return if nb { -EAGAIN } else { RETRY };
                }
                v
            }
            Kind::File { .. } => return -EBADF, // answered above
            Kind::Dir { .. } => return -EISDIR,
            Kind::PipeR(pp) => {
                let mut b = fd::lk(&pp.buf);
                let n = cnt.min(b.len());
                if n == 0 {
                    if pp.writers.load(Ordering::Acquire) == 0 {
                        return 0; // EOF: the last writer closed
                    }
                    return if nb { -EAGAIN } else { RETRY };
                }
                b.drain(..n).collect()
            }
            Kind::PipeW(_) => return -EBADF,
            Kind::Ext(x) => match super::sys3::read_ext(x, cnt, nb) {
                Ok(v) => v, // SELFBUILD2: eventfd / socket
                Err(e) => return e,
            },
        }
    };
    if !p.asp.copy_out(buf, &data, false) {
        return -EFAULT; // LNXZEROPAGE (SR10336): bytes that did not arrive are not counted as read
    }
    data.len() as i64
}

pub fn do_write(p: &mut LinuxProc, fd: u64, buf: u64, cnt: u64, off: Option<u64>) -> i64 {
    let Some(d) = get(p, fd) else { return -EBADF };
    let cnt = cnt.min(1 << 20) as usize;
    if cnt == 0 {
        return 0;
    }
    let cnt = at_once(cnt);
    let mut v = Vec::new();
    if v.try_reserve_exact(cnt).is_err() {
        return una_abi::ENOMEM;
    }
    v.resize(cnt, 0u8);
    if !p.asp.copy_in(buf, &mut v) {
        return -EFAULT;
    }
    write_desc(&d, &v, off, &p.principal)
}

/// SELFBUILD2: the body of `write` on a description, from kernel bytes (`sendfile` shares it).
pub fn write_desc(d: &Desc, v: &[u8], off: Option<u64>, who: &str) -> i64 {
    let nb = d.nonblock();
    let append = d.flags.load(Ordering::Relaxed) & O_APPEND != 0;
    let file = match &*fd::lk(&d.k) {
        Kind::File { write: false, .. } => return -EBADF,
        Kind::File { pin, .. } => Some(pin.clone()),
        _ => None,
    };
    if let Some(pin) = &file {
        let by_place = append || off.is_none();
        let turn = if by_place { d.turn() } else { None };
        if by_place && turn.is_none() {
            return RETRY;
        }
        let t0 = crate::hidstall::now_us();
        let _park = crate::fs::diskwait::kept(); // READSIDE10 (SR10256): the wait for a busy device is a sleep
        let at = if append {
            match obj_size(pin) {
                Ok(n) => n as usize,
                Err(e) => return e, // an append at a guessed end would write over the file's start
            }
        } else {
            off.unwrap_or_else(|| place(d, None)) as usize
        };
        super::meta::coarse(pin);
        let _ = who; // PATHAUTH3 R2.5: a file write goes as the pin's opener (the principal captured at its open)
        let (mut done, mut why) = (0usize, -EIO);
        while done < v.len() {
            if if done > 0 { between() } else { crate::arch::sched::current_kill_armed() } {
                why = -EINTR; // F66 (SR10523): what is written is the answer
                break;
            }
            let (n, r) = write_piece(pin, (at + done) as u64, &v[done..]);
            match r {
                Ok(w) if w > 0 => done += w,
                Err(e) => {
                    why = errno(e, -EIO);
                    write_refused_said((at + done) as u64, n, why);
                    break;
                }
                _ => break,
            }
        }
        if done >= 4096 {
            between(); // or this call's last piece and the next call's first are one absence; what is written is the answer either way
        }
        #[cfg(all(feature = "witness", feature = "unafs", feature = "tests-at-boot"))]
        super::writepause::note(&pin.path, at, v, if done == 0 { why } else { done as i64 });
        WRITE_MAX_US.fetch_max(crate::hidstall::now_us().saturating_sub(t0), Ordering::Relaxed);
        if done == 0 {
            return why;
        }
        if off.is_none() {
            place(d, Some((at + done) as u64));
        }
        return done as i64;
    }
    let mut k = fd::lk(&d.k);
    match &mut *k {
        Kind::Console => {
            console_out(v) as i64
        }
        Kind::PipeW(pp) => {
            pp.push(v, nb)
        }
        Kind::Ext(x) => super::sys3::write_ext(x, v, nb), // SELFBUILD2
        _ => -EBADF,
    }
}

fn iov_io(p: &mut LinuxProc, fd: u64, iov: u64, cnt: u64, write: bool) -> i64 {
    if cnt > 1024 {
        return -EINVAL;
    }
    let (mut total, mut breath) = (0i64, 0i64);
    for i in 0..cnt {
        // F66 (SR10523): 1024 pieces of 1 MiB are one call. Small ones go together, for other writers of a pipe.
        if total > 0 && (crate::arch::sched::current_kill_armed() || (total - breath >= 1 << 20 && crate::fs::diskwait::pause())) {
            return total;
        }
        if total - breath >= 1 << 20 {
            breath = total;
        }
        let mut e = [0u8; 16];
        if !p.asp.copy_in(iov + i * 16, &mut e) {
            return if total > 0 { total } else { -EFAULT };
        }
        let base = u64::from_le_bytes([e[0], e[1], e[2], e[3], e[4], e[5], e[6], e[7]]);
        let len = u64::from_le_bytes([e[8], e[9], e[10], e[11], e[12], e[13], e[14], e[15]]);
        if len == 0 {
            continue;
        }
        let r = if write { do_write(p, fd, base, len, None) } else { do_read(p, fd, base, len, None) };
        if r == RETRY && total > 0 {
            return total;
        }
        if r < 0 {
            return if total > 0 { total } else { r };
        }
        total += r;
        if (r as u64) < len {
            break;
        }
    }
    total
}

fn getdents(p: &mut LinuxProc, fd: u64, buf: u64, cnt: u64) -> i64 {
    let Some(d) = get(p, fd) else { return -EBADF };
    let cnt = cnt.min(65536) as usize;
    let mut out: Vec<u8> = Vec::new();
    let mut n = 0u32;
    loop {
        // F70 (SR10529): each name is looked up on the disk; the descriptor's lock is not held over the pause.
        if n > 0 && (crate::arch::sched::current_kill_armed() || (n % 16 == 0 && crate::fs::diskwait::pause())) {
            break;
        }
        n += 1;
        // The next name; its number is asked of the disk without the lock (SR10885).
        let next = match &*fd::lk(&d.k) {
            Kind::Dir { path, ents, pos, .. } => ents.get(*pos).map(|(name, _)| (*pos, join(path, name))),
            _ => return -ENOTDIR,
        };
        let ino = next.as_ref().map_or(0, |(_, full)| ino_of(full));
        let mut k = fd::lk(&d.k);
        let Kind::Dir { ents, pos, .. } = &mut *k else { return -ENOTDIR };
        if next.is_some_and(|(at, _)| at != *pos) {
            continue; // another thread took that name
        }
        if *pos < ents.len() {
            let (name, is_dir) = &ents[*pos];
            let reclen = (19 + name.len() + 1 + 7) & !7;
            if out.len() + reclen > cnt {
                if out.is_empty() {
                    return -EINVAL; // buffer too small for even one entry
                }
                break;
            }
            let at = out.len();
            out.resize(at + reclen, 0);
            out[at..at + 8].copy_from_slice(&ino.to_le_bytes());
            out[at + 8..at + 16].copy_from_slice(&((*pos + 1) as i64).to_le_bytes());
            out[at + 16..at + 18].copy_from_slice(&(reclen as u16).to_le_bytes());
            out[at + 18] = if *is_dir { 4 } else { 8 }; // DT_DIR / DT_REG (from the FAT directory attribute)
            out[at + 19..at + 19 + name.len()].copy_from_slice(name.as_bytes());
            *pos += 1;
        } else {
            break;
        }
    }
    if !out.is_empty() && !p.asp.copy_out(buf, &out, false) {
        return -EFAULT;
    }
    out.len() as i64
}

fn do_lseek(p: &mut LinuxProc, fd: u64, off: i64, whence: u64) -> i64 {
    let Some(d) = get(p, fd) else { return -EBADF };
    let file = if let Kind::File { pin, .. } = &*fd::lk(&d.k) { Some(pin.clone()) } else { None };
    let turn = file.as_ref().and_then(|_| d.turn());
    if file.is_some() && turn.is_none() {
        return RETRY;
    }
    let size = match file {
        Some(pin) if whence == 2 => match obj_size(&pin) {
            Ok(n) => n as i64,
            Err(e) => return e,
        },
        _ => 0,
    };
    let mut k = fd::lk(&d.k);
    match &mut *k {
        Kind::Console | Kind::PipeR(_) | Kind::PipeW(_) | Kind::Ext(_) => -ESPIPE,
        Kind::Dir { pos, .. } => {
            if off == 0 && whence == 0 {
                *pos = 0;
                0
            } else {
                -EINVAL
            }
        }
        Kind::File { pos, .. } => {
            let base = match whence {
                0 => 0i64,
                1 => *pos as i64,
                2 => size,
                _ => return -EINVAL,
            };
            match base.checked_add(off) {
                Some(n) if n >= 0 => {
                    *pos = n as u64;
                    n
                }
                _ => -EINVAL,
            }
        }
    }
}

fn do_pipe(p: &mut LinuxProc, buf: u64, flags: u64) -> i64 {
    if !p.asp.writable_range(buf, 8) {
        return -EFAULT;
    }
    let Some(kept) = p.asp.books.keep(fd::PIPE_CAP) else { return una_abi::ENOMEM };
    let (r, w) = fd::new_pipe((flags as u32) & fd::O_NONBLOCK, kept);
    let cx = flags & O_CLOEXEC != 0;
    let rf = install(p, r, 0, cx);
    if rf < 0 {
        return rf;
    }
    let wf = install(p, w, 0, cx);
    if wf < 0 {
        p.fds[rf as usize] = None;
        return wf;
    }
    let mut o = [0u8; 8];
    o[0..4].copy_from_slice(&(rf as i32).to_le_bytes());
    o[4..8].copy_from_slice(&(wf as i32).to_le_bytes());
    p.asp.copy_out(buf, &o, false);
    0
}

fn do_dup(p: &mut LinuxProc, old: u64, new: Option<u64>, cloexec: bool) -> i64 {
    let Some(d) = get(p, old) else { return -EBADF };
    match new {
        None => install(p, d, 0, false),
        Some(n) => {
            if n as usize >= MAX_FD {
                return -EBADF;
            }
            if n as usize >= p.fds.len() {
                p.fds.resize(n as usize + 1, None);
            }
            p.fds[n as usize] = Some(FdEnt { d, cloexec });
            n as i64
        }
    }
}

fn do_fcntl(p: &mut LinuxProc, fd: u64, cmd: u64, arg: u64) -> i64 {
    let Some(d) = get(p, fd) else { return -EBADF };
    match cmd {
        0 | 1030 => install(p, d, arg as usize, cmd == 1030), // F_DUPFD / F_DUPFD_CLOEXEC
        1 => p.fds[fd as usize].as_ref().map_or(-EBADF, |e| e.cloexec as i64), // F_GETFD
        2 => {
            if let Some(Some(e)) = p.fds.get_mut(fd as usize) {
                e.cloexec = arg & 1 != 0;
            }
            0
        }
        3 => {
            let f = d.flags.load(Ordering::Relaxed) as i64;
            let acc = match &*fd::lk(&d.k) {
                Kind::File { read: true, write: true, .. } => 2,
                Kind::File { write: true, .. } | Kind::PipeW(_) => 1,
                _ => 0,
            };
            f | acc
        }
        4 => {
            let keep = d.flags.load(Ordering::Relaxed) & !(fd::O_NONBLOCK | O_APPEND);
            d.flags.store(keep | ((arg as u32) & (fd::O_NONBLOCK | O_APPEND)), Ordering::Relaxed);
            0
        }
        _ => -EINVAL,
    }
}

/// poll revents for one description.
pub fn poll_ready(d: &Desc, events: i16) -> i16 {
    const IN: i16 = 1;
    const OUT: i16 = 4;
    const ERR: i16 = 8;
    const HUP: i16 = 16;
    let mut r = 0i16;
    match &*fd::lk(&d.k) {
        Kind::Console => {
            if fd::stdin_has_data() || fd::stdin_eof_pending() {
                r |= IN;
            }
            r |= OUT;
        }
        Kind::File { .. } | Kind::Dir { .. } => r |= IN | OUT,
        Kind::PipeR(pp) => {
            if !fd::lk(&pp.buf).is_empty() {
                r |= IN;
            } else if pp.writers.load(Ordering::Acquire) == 0 {
                r |= HUP;
            }
        }
        Kind::PipeW(pp) => {
            if pp.readers.load(Ordering::Acquire) == 0 {
                r |= ERR;
            } else if fd::lk(&pp.buf).len() < PIPE_CAP {
                r |= OUT;
            }
        }
        Kind::Ext(x) => r |= super::sys3::ready(x), // SELFBUILD2
    }
    r & (events | ERR | HUP)
}

/// `timeout_ms`: <0 = forever, 0 = poll once.
fn do_poll(p: &mut LinuxProc, fds_va: u64, n: u64, timeout_ms: i64) -> i64 {
    if n > 256 {
        return -EINVAL;
    }
    let mut ready = 0i64;
    let mut recs: Vec<[u8; 8]> = Vec::new();
    for i in 0..n {
        let mut e = [0u8; 8];
        if !p.asp.copy_in(fds_va + i * 8, &mut e) {
            return -EFAULT;
        }
        let fd = i32::from_le_bytes([e[0], e[1], e[2], e[3]]);
        let ev = i16::from_le_bytes([e[4], e[5]]);
        let rev: i16 = if fd < 0 { 0 } else { match get(p, fd as u64) { Some(d) => poll_ready(&d, ev) & (ev | 8 | 16), None => 32 /* POLLNVAL */ } }; // SELFBUILD4: revents = asked | ERR | HUP (Rust std polls fds 0-2 with events=0 and expects 0)
        e[6..8].copy_from_slice(&rev.to_le_bytes());
        if rev != 0 {
            ready += 1;
        }
        recs.push(e);
    }
    let now = crate::arch::ms();
    if ready > 0 || timeout_ms == 0 || p.sleep_until.is_some_and(|t| now >= t) {
        p.sleep_until = None;
        for (i, e) in recs.iter().enumerate() {
            if !p.asp.copy_out(fds_va + i as u64 * 8, e, false) {
                return -EFAULT;
            }
        }
        return ready;
    }
    if timeout_ms > 0 && p.sleep_until.is_none() {
        p.sleep_until = Some(now + timeout_ms as u64);
    }
    RETRY
}

fn read_timespec_ms(p: &LinuxProc, va: u64) -> Result<u64, i64> {
    let mut t = [0u8; 16];
    if !p.asp.copy_in(va, &mut t) {
        return Err(-EFAULT);
    }
    let s = i64::from_le_bytes(t[0..8].try_into().unwrap());
    let ns = i64::from_le_bytes(t[8..16].try_into().unwrap());
    if s < 0 || !(0..1_000_000_000).contains(&ns) {
        return Err(-EINVAL);
    }
    Ok((s as u64).min(3600) * 1000 + ns as u64 / 1_000_000)
}

/// `nanosleep` (35) and `clock_nanosleep` (230) on `clock`; `until` = TIMER_ABSTIME: `req` is a time of that clock, asked anew at
/// each look, so a wall clock that is set moves the end (SR10881). Never shorter than asked.
fn do_sleep(p: &mut LinuxProc, clock: u64, until: bool, req_va: u64) -> i64 {
    match clock as u32 {
        0 | 1 | 7 | 8 | 9 | 11 => {}
        2 | 4 | 5 | 6 => return -EOPNOTSUPP, // the processor-time clock too: nothing here counts a process's time
        _ => return -EINVAL,
    }
    let now = crate::arch::ms();
    if until {
        return match read_timespec_up(p, req_va) {
            Ok(ms) if super::dev::now_ms(clock) >= ms => 0,
            Ok(_) => RETRY,
            Err(e) => e,
        };
    }
    match p.sleep_until {
        None => match read_timespec_up(p, req_va) {
            Ok(0) => 0,
            Ok(ms) => {
                p.sleep_until = Some(now.saturating_add(ms).saturating_add(1)); // `now` is up to 1 ms old
                RETRY
            }
            Err(e) => e,
        },
        Some(t) if now >= t => {
            p.sleep_until = None;
            0
        }
        Some(_) => RETRY,
    }
}

/// A signal ended the sleep of call `nr`: what was left of it, where the program asked for that (not with TIMER_ABSTIME).
pub fn sleep_left(p: &mut LinuxProc, nr: u64, a: [u64; 6]) -> Result<(), i64> {
    let rem = match nr {
        35 => a[1],
        230 if a[1] & 1 == 0 => a[3],
        _ => 0,
    };
    let Some(t) = p.sleep_until.filter(|_| rem != 0) else { return Ok(()) };
    let ms = t.saturating_sub(crate::arch::ms());
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&(ms / 1000).to_le_bytes());
    b[8..].copy_from_slice(&(ms % 1000 * 1_000_000).to_le_bytes());
    if p.asp.copy_out(rem, &b, false) { Ok(()) } else { Err(-EFAULT) }
}

/// A `timespec` in ms, rounded up.
fn read_timespec_up(p: &LinuxProc, va: u64) -> Result<u64, i64> {
    let mut t = [0u8; 16];
    if !p.asp.copy_in(va, &mut t) {
        return Err(-EFAULT);
    }
    let (s, ns) = (i64::from_le_bytes(t[..8].try_into().unwrap()), i64::from_le_bytes(t[8..].try_into().unwrap()));
    if s < 0 || !(0..1_000_000_000).contains(&ns) {
        return Err(-EINVAL);
    }
    Ok((s as u64).saturating_mul(1000).saturating_add((ns as u64).div_ceil(1_000_000)))
}

/// The disk an open file is on, as `diskflush` names it.
fn disk_of(pin: &crate::fs::openobj::ObjRef) -> crate::fs::diskflush::Which {
    use crate::fs::{diskflush::Which, openobj::ObjKey};
    match pin.key {
        ObjKey::Native(_) => Which::Root,
        ObjKey::Fat { source, .. } => Which::Of(source),
        ObjKey::Path(_) => Which::All,
    }
}

/// What a new description of the file remembers of its disk: the resets that may have lost writes, so far (SR10861).
pub fn losses(pin: &crate::fs::openobj::ObjRef) -> u32 {
    crate::fs::diskflush::mark(disk_of(pin))
}

/// `fsync`, `fdatasync` (74, 75) and `syncfs` (306) of descriptor `fd`: this program's changed mapped pages of the file, then the
/// disk's own flush. An error is told once to each open file, as Linux does; a disk that cannot be asked (USB) answers yes, and
/// that is said once in the log (SR10880).
fn sync_fd(p: &mut LinuxProc, fd: u64, whole: bool) -> i64 {
    use crate::fs::diskflush::{run_since, Failed, Reached};
    static SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    let Some(d) = get(p, fd) else { return -EBADF };
    let (pin, file) = match &*fd::lk(&d.k) {
        Kind::File { pin, .. } => (pin.clone(), true),
        Kind::Dir { pin, .. } => (pin.clone(), false),
        _ => return -EINVAL,
    };
    let mut rc = if file && !whole { super::vm::fsync(p, &pin) } else { 0 };
    if rc == 0 {
        let mut seen = d.seen.load(Ordering::Acquire);
        rc = match vfs(|_| match run_since(disk_of(&pin), &mut seen) {
            Err(Failed::Busy) => Err(crate::fs::vfs::VfsError::Backend(crate::fs::vfs::BUSY)),
            r => Ok(r),
        }) {
            Ok(Ok(r)) => {
                if r == Reached::Sent && !SAID.swap(true, Ordering::Relaxed) {
                    serial_println!("[linuxabi] fsync: this disk cannot be asked to write its cache out; what was written was sent to it");
                }
                0
            }
            _ => -EIO,
        };
        d.seen.store(seen, Ordering::Release);
    }
    #[cfg(all(feature = "witness", feature = "unafs", feature = "tests-at-boot"))]
    if file && !whole {
        super::writepause::synced(&pin.path, rc);
    }
    rc
}

/// `sync` (162) has no error to give.
fn sync_all() -> i64 {
    use crate::fs::diskflush::{run, Failed, Which};
    let r = vfs(|_| match run(Which::All) {
        Err(Failed::Busy) => Err(crate::fs::vfs::VfsError::Backend(crate::fs::vfs::BUSY)),
        r => Ok(r),
    });
    if !matches!(r, Ok(Ok(_))) {
        serial_println!("[linuxabi] sync: a disk did not say its data is saved");
    }
    0
}

/// The errno that keeps `full` from being run: a folder, or a file without the execute bit `stat` shows (`dev::mode`).
pub fn no_run(full: &str, who: &str) -> Result<(), i64> {
    let (dir, _) = stat_full(full, who)?;
    if dir || super::dev::mode(full, false, who) & 0o111 == 0 { Err(-EACCES) } else { Ok(()) }
}

fn do_access(p: &LinuxProc, dirfd: i64, path_va: u64, mode: u64) -> i64 {
    let full = match resolve(p, dirfd, path_va) {
        Ok(f) => f,
        Err(e) => return e,
    };
    if mode & !7 != 0 {
        return -EINVAL;
    }
    let dir = match stat_full(&full, &p.principal) {
        Ok(s) => s.0,
        Err(e) => return e,
    };
    if mode & 1 != 0 && !dir {
        if let Err(e) = no_run(&full, &p.principal) {
            return e; // SR10881
        }
    }
    if mode & 2 != 0 && super::dev::at(&full).is_none() {
        if let Err(e) = may_write(&full, &p.principal, crate::fs::pathauth::Intent::Object) {
            return e; // PATHAUTH2 (SR10257)
        }
    }
    0
}

/// Does the program's person hold WRITE there? `-EACCES`, or `-EAGAIN` for a volume that stayed busy (never a refusal).
fn may_write(full: &str, who: &str, intent: crate::fs::pathauth::Intent) -> Result<(), i64> {
    if super::dev::ours(full) {
        return Err(-EACCES); // SR10807
    }
    vfs(|mt| crate::fs::pathauth::may_write(mt, full, who, intent)).map_err(|e| errno(e, -EACCES))
}

fn do_mkdir(p: &LinuxProc, dirfd: i64, path_va: u64) -> i64 {
    let full = match resolve(p, dirfd, path_va) {
        Ok(f) => f,
        Err(e) => return e,
    };
    mkdir_as(&full, &p.principal)
}

/// `mkdir` of the absolute `full` as `who` (the witness's `mkdir-exists-eexist` leg asks it directly).
pub fn mkdir_as(full: &str, who: &str) -> i64 {
    use crate::fs::vfs::NodeKind;
    let _park = crate::fs::diskwait::kept(); // READSIDE10 (SR10256): the wait for a busy device is a sleep
    // SR10804: existence before permission, as Linux answers. `stat_full` is the caller's own `stat`, so nothing is told here
    // that it would not tell.
    match stat_full(full, who) {
        Ok(_) => return -EEXIST,
        Err(e) if e != -ENOENT => return e,
        Err(_) => {}
    }
    if let Err(e) = may_write(full, who, crate::fs::pathauth::Intent::Create) {
        return e; // PATHAUTH2 (SR10257): authorized as the person
    }
    match vfs(|mt| mt.create(full, NodeKind::Dir, who)) {
        Ok(_) => 0,
        Err(e) => acl_errno(e),
    }
}

fn do_unlink(p: &LinuxProc, dirfd: i64, path_va: u64, rmdir: bool) -> i64 {
    let full = match resolve(p, dirfd, path_va) {
        Ok(f) => f,
        Err(e) => return e,
    };
    let who = p.principal.clone();
    let _park = crate::fs::diskwait::kept(); // READSIDE10 (SR10256): the wait for a busy device is a sleep
    let (dir, _) = match stat_full(&full, &p.principal) {
        Ok(v) => v,
        Err(e) => return e, // SR10804: a name that is not there is ENOENT whatever the folder's rights
    };
    if let Err(e) = may_write(&full, &who, crate::fs::pathauth::Intent::Object) {
        return e; // PATHAUTH2 (SR10257)
    }
    if dir != rmdir {
        return if dir { -EISDIR } else { -ENOTDIR };
    }
    match vfs(|mt| if rmdir { mt.remove_dir(&full, &who) } else { mt.unlink(&full, &who) }) {
        Ok(()) => 0,
        Err(crate::fs::vfs::VfsError::Denied) => -EACCES,
        Err(e) => errno(e, if rmdir { -ENOTEMPTY } else { -EACCES }),
    }
}

/// "Not on one volume" makes `mv` copy and then delete; it was told that it had no permission (SR11054).
pub const EXDEV: i64 = 18;

/// Can one step take `from` to `to`? A volume that cannot be asked says so itself, in the step.
pub fn one_volume(from: &str, to: &str) -> bool {
    vfs(|mt| mt.same_volume(from, to)) != Ok(false)
}

fn do_rename(p: &LinuxProc, from_va: u64, to_va: u64) -> i64 {
    let who = p.principal.clone();
    let (f, t) = match (resolve(p, AT_FDCWD, from_va), resolve(p, AT_FDCWD, to_va)) {
        (Ok(f), Ok(t)) => (f, t),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let _park = crate::fs::diskwait::kept(); // READSIDE10 (SR10256): the wait for a busy device is a sleep
    if let Err(e) = stat_full(&f, &p.principal) {
        return e;
    }
    if !one_volume(&f, &t) {
        return -EXDEV;
    }
    if let Err(e) = may_write(&f, &who, crate::fs::pathauth::Intent::Object).and_then(|()| may_write(&t, &who, crate::fs::pathauth::Intent::Create)) {
        return e; // PATHAUTH2 (SR10257)
    }
    // UNLINKRING-SAVE (SR10262): over an existing file (an editor's `write temp, rename`), which hands its versions on. FAT has
    // no such step and refuses as before.
    let file = |p: &str| matches!(stat_full(p, &who), Ok((false, _)));
    let over = file(&f) && file(&t);
    let r = vfs(|mt| if over { mt.rename_over(&f, &t, &who, &who, crate::fs::vfs::Keep::Program) } else { mt.rename(&f, &t, &who) });
    #[cfg(feature = "unafs")]
    super::history::note_stack();
    match r {
        Ok(()) => 0,
        Err(e) => errno(e, -EACCES),
    }
}

/// The limits in force, soft and hard: the stack is 8 MiB, no core file is written (SR10805).
pub fn rlimit(res: u64) -> [u8; 16] {
    let (cur, max) = match res {
        3 => (8u64 << 20, 8 << 20),
        4 => (0, 0),
        7 => (MAX_FD as u64, MAX_FD as u64),
        _ => (u64::MAX, u64::MAX),
    };
    let mut o = [0u8; 16];
    o[0..8].copy_from_slice(&cur.to_le_bytes());
    o[8..16].copy_from_slice(&max.to_le_bytes());
    o
}

fn now_ts(p: &LinuxProc, clock: u64, buf: u64) -> i64 {
    let ms = super::dev::now_ms(clock);
    let mut t = [0u8; 16];
    t[0..8].copy_from_slice(&(ms / 1000).to_le_bytes());
    t[8..16].copy_from_slice(&((ms % 1000) * 1_000_000).to_le_bytes());
    if p.asp.copy_out(buf, &t, false) { 0 } else { -EFAULT }
}

pub fn handle(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64, nr: u64, a: [u64; 6]) -> i64 {
    // The last guard, for the small things that have no bound of their own to ask (a child, a thread, a new image, an event queue). Ranges,
    // pipes, sockets and folders ask where they grow. No call that gives memory back is in the list (SR10809, SR10936).
    if matches!(nr, 56 | 57 | 58 | 59 | 284 | 290 | 291 | 322 | 435) && super::vm::heap_low() {
        return una_abi::ENOMEM;
    }
    match nr {
        0 => do_read(p, a[0], a[1], a[2], None),
        1 => do_write(p, a[0], a[1], a[2], None),
        17 => do_read(p, a[0], a[1], a[2], Some(a[3])),
        18 => do_write(p, a[0], a[1], a[2], Some(a[3])),
        19 => iov_io(p, a[0], a[1], a[2], false),
        20 => iov_io(p, a[0], a[1], a[2], true),
        2 => do_open(p, AT_FDCWD, a[0], a[1], a[2]),
        257 => do_open(p, a[0] as i64, a[1], a[2], a[3]),
        3 => {
            let Some(d) = get(p, a[0]) else { return -EBADF };
            if let Kind::File { pin, .. } = &*fd::lk(&d.k) {
                super::reclock::release(info.pid, Some(crate::fs::openobj::ino(pin))); // SR10803
            }
            drop(d);
            p.fds[a[0] as usize] = None; // dropping the last Arc<Desc> of a pipe end is the EOF/EPIPE edge
            0
        }
        4 | 6 => stat_out(p, super::sys3::meta_at(p, AT_FDCWD, a[0], false), a[1]),
        5 => stat_out(p, super::sys3::fd_meta(p, a[0]), a[1]),
        262 => stat_out(p, super::sys3::meta_at(p, a[0] as i64, a[1], a[3] & AT_EMPTY_PATH != 0), a[2]),
        7 => do_poll(p, a[0], a[1], a[2] as i32 as i64),
        271 => {
            // ppoll(fds, n, timespec*, sigmask, sz)
            let t = if a[2] == 0 {
                -1
            } else {
                match read_timespec_ms(p, a[2]) {
                    Ok(ms) => ms as i64,
                    Err(e) => return e,
                }
            };
            do_poll(p, a[0], a[1], t)
        }
        8 => do_lseek(p, a[0], a[1] as i64, a[2]),
        9 => super::vm::mmap(p, a[0], a[1], a[2], a[3], a[4], a[5]), // SELFBUILD3: lazy VMAs (vm.rs)
        10 => super::vm::mprotect(p, a[0], a[1], a[2]),
        11 => super::vm::munmap(p, a[0], a[1]),
        12 => super::vm::brk(p, a[0]),
        26 => super::vm::msync(p, a[0], a[1], a[2]),
        27 => super::vm::mincore(p, a[0], a[1], a[2]),
        13 => super::signal::sigaction(p, info, a), // SELFBUILD2: a per-process handler table (SELFBUILD1 accepted, never delivered)
        14 => super::signal::sigprocmask(p, info, a), // SELFBUILD2: a real blocked mask
        16 => {
            // ioctl: FIONBIO and its like on any descriptor (SR10791); TCGETS / TIOCGWINSZ on the console say "tty"; all else is -ENOTTY
            if let Some(r) = super::sys3::fd_ioctl(p, a[0], a[1] as u32, a[2]) {
                return r;
            }
            let is_con = get(p, a[0]).is_some_and(|d| matches!(&*fd::lk(&d.k), Kind::Console));
            if let Some(r) = is_con.then(|| super::tty::ioctl(p, a[1] & 0xffff_ffff, a[2]).or_else(|| super::job::ioctl(p, info, a[1] & 0xffff_ffff, a[2]))).flatten() {
                r
            } else if is_con && a[1] == 0x5413 {
                // only a terminal has a size: `isatty` of musl is this call alone (SR10881)
                // TERMCOLOR M3 — TIOCGWINSZ: struct winsize { u16 rows, cols, xpixel, ypixel } from the console's geometry
                let (c, r) = crate::console::geometry();
                let mut ws = [0u8; 8];
                ws[0..2].copy_from_slice(&(r.min(65535) as u16).to_le_bytes());
                ws[2..4].copy_from_slice(&(c.min(65535) as u16).to_le_bytes());
                if p.asp.copy_out(a[2], &ws, false) { 0 } else { -EFAULT }
            } else {
                -ENOTTY
            }
        }
        21 => do_access(p, AT_FDCWD, a[0], a[1]),
        269 | 439 => do_access(p, a[0] as i64, a[1], a[2]), // 439: faccessat2, its flags as Linux's libc uses them
        22 => do_pipe(p, a[0], 0),
        293 => do_pipe(p, a[0], a[1]),
        24 => 0, // sched_yield: `dispatch` yields once no lock is held
        28 => super::vm::madvise(p, a[0], a[1], a[2]), // SELFBUILD3: DONTNEED/FREE drop pages
        32 => do_dup(p, a[0], None, false),
        33 => {
            if a[0] == a[1] {
                return if get(p, a[0]).is_some() { a[1] as i64 } else { -EBADF };
            }
            do_dup(p, a[0], Some(a[1]), false)
        }
        292 => {
            if a[0] == a[1] {
                return -EINVAL;
            }
            do_dup(p, a[0], Some(a[1]), a[2] & O_CLOEXEC != 0)
        }
        35 => do_sleep(p, 1, false, a[0]),
        230 => do_sleep(p, a[0], a[1] & 1 != 0, a[2]),
        162 => sync_all(),
        306 => sync_fd(p, a[0], true),
        39 => info.pid as i64,
        186 => super::thread::gettid(info), // SELFBUILD2: tid != tgid in a threaded process
        218 => super::thread::set_tid_address(info, a[0]),
        15 => super::signal::sigreturn(p, info, ktop), // SELFBUILD2 M3
        130 => super::signal::sigsuspend(p, info, a),
        34 => RETRY, // pause: until a caught signal ends it (-EINTR from the dispatch loop)
        202 => super::thread::futex(p, info, a), // SELFBUILD2 M1
        435 => if super::principal_ended(&p.principal) { -11 } else { super::thread::clone3(p, info, ktop, a) }, // review C6 (SR10269): an ended session's process makes no child (-EAGAIN)
        110 => info.ppid.load(Ordering::Acquire) as i64,
        56 => if super::principal_ended(&p.principal) { -11 } else { proc::clone(p, info, ktop, a) }, // review C6: -EAGAIN
        57 | 58 => if super::principal_ended(&p.principal) { -11 } else { proc::fork(p, info, ktop, 0) }, // review C6: -EAGAIN
        59 => proc::execve(p, info, ktop, a[0], a[1], a[2]),
        61 => proc::wait4(p, info, a[0] as i32 as i64, a[1], a[2]),
        247 => proc::waitid(p, info, a[0], a[1], a[2], a[3]),
        62 => proc::kill(info, a[0] as i32 as i64, a[1]),
        200 => proc::tgkill(info, None, a[0] as u32, a[1]),
        234 => proc::tgkill(info, Some(a[0] as u32), a[1] as u32, a[2]),
        109 => proc::setpgid(info, a[0], a[1]),
        111 => info.pgid.load(Ordering::Acquire) as i64,
        121 => proc::getpgid(info, a[0]),
        112 => {
            info.pgid.store(info.pid, Ordering::Release);
            info.pid as i64
        }
        124 => info.pgid.load(Ordering::Acquire) as i64,
        63 => {
            let mut u = [0u8; 390];
            for (i, s) in ["Linux", "unaos", "6.1.0-unaos", "#1 UnaOS linuxabi", "x86_64", "(none)"].iter().enumerate() {
                u[i * 65..i * 65 + s.len()].copy_from_slice(s.as_bytes());
            }
            if p.asp.copy_out(a[0], &u, false) { 0 } else { -EFAULT }
        }
        72 if (5..=7).contains(&a[1]) => super::reclock::fcntl(p, info.pid, a[0], a[1], a[2]), // SR10803
        72 => do_fcntl(p, a[0], a[1], a[2]),
        79 => {
            let mut c = Vec::from(p.cwd.as_bytes());
            c.push(0);
            if (c.len() as u64) > a[1] {
                return -34; // ERANGE
            }
            if p.asp.copy_out(a[0], &c, false) { c.len() as i64 } else { -EFAULT }
        }
        80 => {
            let full = match resolve(p, AT_FDCWD, a[0]) {
                Ok(f) => f,
                Err(e) => return e,
            };
            match stat_full(&full, &p.principal) {
                Ok((true, _)) => {
                    p.cwd = full;
                    0
                }
                Ok(_) => -ENOTDIR,
                Err(e) => e,
            }
        }
        82 => do_rename(p, a[0], a[1]),
        83 => do_mkdir(p, AT_FDCWD, a[0]),
        258 => do_mkdir(p, a[0] as i64, a[1]),
        84 => do_unlink(p, AT_FDCWD, a[0], true),
        87 => do_unlink(p, AT_FDCWD, a[0], false),
        263 => do_unlink(p, a[0] as i64, a[1], a[2] & AT_REMOVEDIR != 0),
        89 | 267 => super::sys2::readlink(p, nr, a), // readlink: no symlinks exist (EINVAL = "not a symlink"); SELFBUILD1: /proc/self/exe
        95 => {
            let old = p.umask;
            p.umask = (a[0] & 0o777) as u32;
            old as i64
        }
        96 => {
            let ms = super::dev::now_ms(0);
            let mut t = [0u8; 16];
            t[0..8].copy_from_slice(&(ms / 1000).to_le_bytes());
            t[8..16].copy_from_slice(&((ms % 1000) * 1000).to_le_bytes());
            if a[0] == 0 || p.asp.copy_out(a[0], &t, false) { 0 } else { -EFAULT }
        }
        97 => {
            if p.asp.copy_out(a[1], &rlimit(a[0]), false) { 0 } else { -EFAULT }
        }
        302 => {
            if a[3] != 0 && !p.asp.copy_out(a[3], &rlimit(a[1]), false) {
                return -EFAULT;
            }
            if a[2] != 0 { super::sys2::setrlimit(p, a[1], a[2]) } else { 0 }
        }
        99 => {
            let mut s = [0u8; 112];
            s[0..8].copy_from_slice(&((crate::arch::ms() / 1000) as i64).to_le_bytes());
            let (total, free) = super::vm::sysinfo_bytes(p.asp.pages()); // SELFBUILD3: the resident budget
            s[32..40].copy_from_slice(&total.to_le_bytes());
            s[40..48].copy_from_slice(&free.to_le_bytes());
            s[80..82].copy_from_slice(&(proc::live_count() as u16).to_le_bytes());
            s[104..108].copy_from_slice(&1u32.to_le_bytes());
            if p.asp.copy_out(a[0], &s, false) { 0 } else { -EFAULT }
        }
        217 => getdents(p, a[0], a[1], a[2]),
        158 => match a[0] {
            0x1002 => {
                if x86_64::VirtAddr::try_new(a[1]).is_err() {
                    return -EINVAL;
                }
                p.fs_base = a[1];
                super::fs_tab_set(super::thread::key_for(info.pml4), a[1]); // SELFBUILD2: per-thread FS_BASE
                if let Ok(v) = x86_64::VirtAddr::try_new(a[1]) {
                    x86_64::registers::model_specific::FsBase::write(v);
                }
                0
            }
            0x1003 => {
                let fs = super::fs_tab_get(super::thread::key_for(info.pml4)).unwrap_or(p.fs_base); // SELFBUILD2
                if p.asp.copy_out(a[1], &fs.to_le_bytes(), false) { 0 } else { -EFAULT }
            }
            _ => -EINVAL,
        },
        228 if a[0] > 11 => -EINVAL,
        228 => now_ts(p, a[0], a[1]),
        273 => 0, // set_robust_list
        102 | 104 | 107 | 108 | 105 | 106 | 113 | 114 => 0,
        74 | 75 => {
            // fsync / fdatasync: a `write` is written through; the file's changed mapped pages go home here (SR10442)
            sync_fd(p, a[0], false)
        }
        25 => super::remap::mremap(p, a[0], a[1], a[2], a[3], a[4]), // SELFBUILD5: grow in place / move the VMA's leaves
        131 => super::remap::sigaltstack(p, info, ktop, a[0], a[1]), // SELFBUILD5: per thread, honoured at delivery
        309 => super::remap::getcpu(p, a[0], a[1]), // SELFBUILD5
        7504..=7507 => super::ldso::gate(p, info, nr, a), // SELFBUILD6: the loader trampoline's dlopen/dlsym/dlclose/dladdr gates
        _ => match super::sys2::handle(p, info, nr, a) {
            Some(r) => r,
            None => {
                super::note_enosys(nr);
                -ENOSYS
            }
        },
    }
}

/// PATHAUTH3 R1a (SR10269): the witness's `linux-captured` leg — one `write` through the description body every Linux
/// write takes, as the principal `who` a process captured at its start (the live session is not consulted).
pub fn pathwit_captured_write(path: &str, who: &str) -> i64 {
    let pin = match open_pin(path, true, who) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let d = Desc::new(Kind::File { path: String::from(path), pos: 0, read: false, write: true, pin }, 0);
    write_desc(&d, b"c", Some(0), who)
}

/// A refused file write is said (the first 16 of a boot): many programs do not look at the answer of their last writes, and
/// the file they leave is then short or has a hole that nothing else explains.
/// The most bytes of one write to a file. A program that is being ended ends between two.
pub const WRITE_PIECE: usize = 256 << 10;

fn write_refused_said(at: u64, len: usize, rc: i64) {
    static SAID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    let n = SAID.fetch_add(1, Ordering::Relaxed);
    if n < 16 {
        serial_println!("[linuxabi] file write refused at={} len={} rc={} n={}", at, len, rc, n + 1);
    }
}
