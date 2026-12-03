// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fulfiller
//!
//! PATHAUTH (LEDGER SR10251) — the ONE body of the ring-3 path door, `SYS_PATH_READ` (59) / `SYS_PATH_WRITE` (60), on
//! both arches (x86 `sys_pathio`, aarch64 `sys_pathio`, and the fixtures' `arch::syscall::path_write_as`). It answers
//! "which principal does this request act as" with a constant: the CALLER's, the ATTRSURF string the arch hands in
//! (`user:<name>#<uid>` or `anon`). No path prefix lends another principal; the selfdiag installer grant that did
//! (`selfdiag::principal_for`: KERNEL over `/system`, `/SRC`, `/var/log/diag.*`) is gone. "May it" is the volume's
//! own ACL, asked through the `MountTable` verbs with that principal: native `unafs::read_authz` /
//! `vfs::native_write_authz` (owner and `grants:` rows, ROOTACL `system`), the machine store's path wall, and for FAT
//! `FatBackend::authorize_read` (the boot FAT's posture, `pathauth_core::boot_fat_read`) / `authorize_write`.
//!
//! Request layout: una-abi's SELFDIAG PATH_IO block, parsed by `pathauth_core::parse_request` (x86's rules: a read
//! carries no data and no flag but LIST; `/` is a path only for a listing). Reads open AS THE CALLER before a byte
//! moves (`open_read`); a listing is `list_as`; TRUNC truncates IN PLACE (an unlink + create would drop the file's
//! owner and `grants:` rows); UNLINK is the flag alone; RENAME is `vfs::ring3_rename`. Wire, every write:
//! `[pathwrite] path=<p> principal=<who> flags=<f> off=<o> bytes=<n> -> ok=<n>|errno=<e>`.

use alloc::vec::Vec;

use crate::fs::vfs::{NodeKind, VfsError};

fn errno(e: VfsError) -> i64 {
    crate::fs::attrsys::errno_of(&e)
}

/// The door: `inb` is the whole request, `caller` the calling program's principal, `cap` the read ceiling. Returns
/// `(bytes to copy out, return value)` or `-errno`.
pub fn fulfil(nr: u64, inb: &[u8], caller: &str, cap: usize) -> Result<(Vec<u8>, i64), i64> {
    let read = nr == una_abi::SYS_PATH_READ;
    if !read && nr != una_abi::SYS_PATH_WRITE {
        return Err(una_abi::EINVAL);
    }
    let q = pathauth_core::parse_request(inb, read, una_abi::PATH_R_LIST, una_abi::PATH_IO_PATH_MAX).map_err(|_| una_abi::EINVAL)?;
    if read {
        return read_as(q.path, q.flags, q.off, cap, caller);
    }
    let r = write_as(q.path, q.flags, q.off, q.data, caller);
    if r >= 0 {
        serial_println!("[pathwrite] path={} principal={} flags={:#x} off={} bytes={} -> ok={}", q.path, caller, q.flags, q.off, q.data.len(), r);
        Ok((Vec::new(), r))
    } else {
        serial_println!("[pathwrite] path={} principal={} flags={:#x} off={} bytes={} -> errno={}", q.path, caller, q.flags, q.off, q.data.len(), r);
        Err(r)
    }
}

/// `SYS_PATH_READ` as `who`: a listing (`PATH_R_LIST`) or up to `cap` bytes at `off`.
fn read_as(path: &str, flags: u16, off: u64, cap: usize, who: &str) -> Result<(Vec<u8>, i64), i64> {
    let list = flags & una_abi::PATH_R_LIST != 0;
    #[cfg(feature = "sonde")]
    if !list && path == crate::sonde::DEPTH0_PATH {
        return crate::sonde::depth0_read(off, cap); // SONDE2 (SR105): the published depth frame, by name, before any volume walk
    }
    #[cfg(feature = "selfdiag")]
    if !list && pathauth_core::public_face(path) {
        if let Some(b) = crate::video::text::resident_read(path, off, cap) {
            let k = b.len() as i64;
            return Ok((b, k)); // LUMENFAST (B507): a face the kernel holds, under the public font trees only
        }
    }
    let mt = crate::shell::vfs_mount_table();
    if list {
        let ents = mt.list_as(path, who).map_err(|e| hide_absent(&mt, path, who, errno(e)))?;
        let out = crate::fs::vfs::listing_window(&ents, off, cap);
        let n = out.len() as i64;
        return Ok((out, n));
    }
    let st = mt.open_read(path, who).map_err(|e| hide_absent(&mt, path, who, errno(e)))?;
    if st.kind == NodeKind::Dir {
        return Err(una_abi::EISDIR);
    }
    if off >= st.size || cap == 0 {
        return Ok((Vec::new(), 0));
    }
    let b = mt.read(path, off, ((st.size - off) as usize).min(cap)).map_err(errno)?;
    let k = b.len() as i64;
    Ok((b, k))
}

/// The write verbs of `SYS_PATH_WRITE` for `who` over the live namespace — `PATH_W_RENAME` alone (`from` = the path,
/// `to` = the data), `PATH_W_UNLINK` alone (empty data, offset 0), `PATH_W_MKDIRS` (each missing parent created as
/// `who`), `PATH_W_TRUNC` (offset 0: truncate in place, or create when missing, then write), else a write at `off`
/// into an existing file (`off <= size`). Bytes written, or a negative errno. `who` is whoever the caller is.
pub fn write_as(path: &str, flags: u16, off: u64, data: &[u8], who: &str) -> i64 {
    if !pathauth_core::path_ok(path, una_abi::PATH_IO_PATH_MAX) || data.len() > una_abi::PATH_IO_MAX {
        return una_abi::EINVAL;
    }
    let mt = crate::shell::vfs_mount_table();
    stamp_trees_once(&mt); // PATHAUTH2 (SR10257): no ring-3 door acts on an unstamped root
    // PATHAUTH2 (SR10257) 1e: AUTHORIZE FIRST, every sub-verb. Before anything is said about `path` (its kind, its size,
    // whether it exists) the caller must hold WRITE where the verb acts: the path when it exists, else its nearest
    // existing ancestor (where a create or MKDIRS lands). An unauthorized caller gets `-EACCES` whatever the path holds.
    if !may_write_at(&mt, path, who) {
        return una_abi::EACCES;
    }
    if flags == una_abi::PATH_W_RENAME && !may_write_at(&mt, core::str::from_utf8(data).unwrap_or("/"), who) {
        return una_abi::EACCES; // the destination's directory is asked too, before EEXIST / ENOENT can answer
    }
    #[cfg(feature = "selfdiag")]
    crate::video::text::resident_forget(path); // LUMENFAST (B507): the file changes; the resident copy no longer stands for it
    if flags == una_abi::PATH_W_RENAME {
        #[cfg(feature = "selfdiag")]
        crate::video::text::resident_forget(core::str::from_utf8(data).unwrap_or(""));
        return crate::fs::vfs::ring3_rename(&mt, path, off, data, who);
    }
    if flags & !(una_abi::PATH_W_TRUNC | una_abi::PATH_W_MKDIRS | una_abi::PATH_W_UNLINK) != 0 {
        return una_abi::EINVAL;
    }
    if flags & una_abi::PATH_W_UNLINK != 0 {
        if !data.is_empty() || off != 0 || flags != una_abi::PATH_W_UNLINK {
            return una_abi::EINVAL;
        }
        return match mt.unlink(path, who) {
            Ok(()) => 0,
            Err(e) => errno(e),
        };
    }
    if flags & una_abi::PATH_W_MKDIRS != 0 {
        let mut i = 1;
        while let Some(k) = path[i..].find('/') {
            let d = &path[..i + k];
            match mt.stat(d) {
                Ok(st) if st.kind == NodeKind::Dir => {}
                Ok(_) => return una_abi::ENOTDIR,
                Err(_) => {
                    if let Err(e) = mt.create(d, NodeKind::Dir, who) {
                        return errno(e);
                    }
                }
            }
            i += k + 1;
        }
    }
    if flags & una_abi::PATH_W_TRUNC != 0 {
        if off != 0 {
            return una_abi::EINVAL;
        }
        let made = match mt.stat(path) {
            Ok(st) if st.kind == NodeKind::Dir => return una_abi::EISDIR,
            Ok(_) => mt.truncate(path, 0, who).map(|_| ()),
            Err(_) => mt.create(path, NodeKind::File, who).map(|_| ()),
        };
        if let Err(e) = made {
            return errno(e);
        }
    } else {
        match mt.stat(path) {
            Ok(st) if st.kind == NodeKind::Dir => return una_abi::EISDIR,
            Ok(st) if off > st.size => return una_abi::EINVAL,
            Ok(_) => {}
            Err(e) => return errno(e),
        }
    }
    let mut done = 0usize;
    while done < data.len() {
        match mt.write(path, off + done as u64, &data[done..], who) {
            Ok(0) => return una_abi::EIO,
            Ok(w) => done += w,
            Err(e) => return errno(e),
        }
    }
    done as i64
}

/// PATHAUTH2 (SR10257): does `who` hold WRITE at `path` — the path itself when it exists, else its nearest existing
/// ancestor (`pathauth_core::nearest_existing`)? The volume's own write posture answers (`MountTable::authorize_write`:
/// the machine-store and kernel-record wall, then the backend's ACL).
pub fn may_write_at(mt: &crate::fs::vfs::MountTable, path: &str, who: &str) -> bool {
    let at = pathauth_core::nearest_existing(path, |p| mt.stat(p).is_ok());
    mt.authorize_write(at, who).is_ok()
}

/// PATHAUTH2 (SR10257): a `-ENOENT` is said only to a caller who may READ (list) the nearest existing ancestor; anyone
/// else learns `-EACCES`, so another home's files are not an existence oracle. Every other errno passes through.
pub fn hide_absent(mt: &crate::fs::vfs::MountTable, path: &str, who: &str, e: i64) -> i64 {
    if e != una_abi::ENOENT || who == crate::fs::vfs::KERNEL_PRINCIPAL {
        return e;
    }
    let at = pathauth_core::nearest_existing(path, |p| mt.stat(p).is_ok());
    if mt.open_read(at, who).is_ok() { e } else { una_abi::EACCES }
}

/// PATHAUTH2 (SR10257): has [`stamp_trees_once`] completed on this boot? (A cheap test for doors that run often.)
pub fn trees_stamped() -> bool {
    STAMP_STATE.load(core::sync::atomic::Ordering::Acquire) == 2
}

/// [`stamp_trees_once`]'s state: 0 not yet, 1 running, 2 done.
static STAMP_STATE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// PATHAUTH2 (SR10257): stamp the kernel's own directories once per boot on a native root — `pathauth_core::
/// KERNEL_TREES` take `machine` (any other row replaced: a squatted `/home` on an old volume is taken back; its homes
/// are judged one by one at `ensure_home`), `/var/tmp` (the public scratch) is made and carries no row, and every
/// row-less direct entry of `/var/log` takes `machine`. Called before the kernel's first writes under them (bootwit,
/// bootlog, the panic log, `ensure_home`) and before every ring-3 mutating door acts (the path door, the attribute
/// set, the Linux ABI's writers) — not from the per-verb table builder, which must touch no disk. Kernel authority. One line, the first time.
pub fn stamp_trees_once(mt: &crate::fs::vfs::MountTable) {
    use core::sync::atomic::Ordering;
    use crate::fs::vfs::{AttrValue, NodeKind, KERNEL_PRINCIPAL as K};
    #[allow(non_snake_case)]
    let STATE = &STAMP_STATE;
    if STATE.load(Ordering::Acquire) == 2 || !matches!(mt.volume_name("/"), Ok(v) if v == "native") {
        return;
    }
    if STATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    let mut wrote = 0usize;
    for d in pathauth_core::KERNEL_TREES {
        if d != "/" && mt.stat(d).is_err() {
            let _ = mt.create(d, NodeKind::Dir, K);
        }
        let row = match mt.get_attr(d, "owner", K) {
            Ok(AttrValue::Str(s)) => Some(s),
            _ => None,
        };
        if row.as_deref() != Some(pathauth_core::MACHINE_OWNER)
            && mt.set_attr(d, "owner", AttrValue::Str(alloc::string::String::from(pathauth_core::MACHINE_OWNER)), K).is_ok()
        {
            wrote += 1;
        }
    }
    let scratch = pathauth_core::PUBLIC_SCRATCH;
    if mt.stat(scratch).is_err() {
        let _ = mt.create(scratch, NodeKind::Dir, K);
    }
    let _ = mt.remove_attr(scratch, "owner", K);
    let mut logs = 0usize;
    if let Ok(ents) = mt.read_dir("/var/log") {
        for e in ents.iter().take(512) {
            let p = alloc::format!("/var/log/{}", e.name);
            if matches!(mt.get_attr(&p, "owner", K), Err(crate::fs::vfs::VfsError::Backend("no-attr")))
                && mt.set_attr(&p, "owner", AttrValue::Str(alloc::string::String::from(pathauth_core::MACHINE_OWNER)), K).is_ok()
            {
                logs += 1;
            }
        }
    }
    STATE.store(2, Ordering::Release);
    serial_println!("[pathauth] trees owner=machine dirs={} stamped={} scratch={} varlog_rows={}", pathauth_core::KERNEL_TREES.len(), wrote, scratch, logs);
}

/// PATHAUTH2 (SR10257): the logged-in person's principal, `user:<name>#<uid>` (the never-reissued uid), or `None`
/// with no session — what the kernel acts AS when it acts for the person at the glass (the panic log viewer, the Trash).
pub fn session_principal() -> Option<alloc::string::String> {
    #[cfg(all(feature = "login", any(target_arch = "x86_64", feature = "aarch64_el0")))]
    {
        let mut b = [0u8; 32];
        let n = crate::arch::syscall::session_name(&mut b)?;
        let name = core::str::from_utf8(&b[..n]).ok()?;
        let uid = crate::fs::users::id_of(name.as_bytes())?;
        return Some(alloc::format!("user:{}#{}", name, uid));
    }
    #[allow(unreachable_code)]
    None
}

// The core's header length is una-abi's (the core has no dependency to read it from).
const _: () = assert!(pathauth_core::HDR_LEN == una_abi::PATH_IO_HDR_LEN);

/// PATHAUTH H2: the descriptor owner row of the boot-FAT file at `vol_path`, as the descriptor surface's own check
/// (each arch's `owned_access_ok`) answers it for `principal` — consulted for the CURRENT task only when that task's
/// own principal IS `principal`; a row seen on behalf of anyone else refuses. A build with no ring 3 has no rows.
pub fn owner_row(source: crate::fs::fat::BlockSource, vol_path: &str, principal: &str) -> pathauth_core::Row {
    #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
    {
        return crate::arch::syscall::fat_owner_row(source, vol_path, principal);
    }
    #[cfg(not(any(target_arch = "x86_64", feature = "aarch64_el0")))]
    {
        let _ = (source, vol_path, principal);
        pathauth_core::Row::None
    }
}

/// PATHAUTH H2: one wire line per refusal reason per boot — `[pathauth] boot-fat read refused path=<p> principal=<who>
/// reason=<r>`.
pub fn say_refused(vol_path: &str, principal: &str, reason: &'static str) {
    use core::sync::atomic::{AtomicU32, Ordering};
    static SAID: AtomicU32 = AtomicU32::new(0);
    let bit = match reason {
        "kernel-only" => 1,
        "owner-row" => 2,
        "owner-row-unknown" => 4,
        "another-home" => 8,
        "unnamed-tree" => 16,
        _ => 32,
    };
    if SAID.fetch_or(bit, Ordering::AcqRel) & bit == 0 {
        serial_println!("[pathauth] boot-fat read refused path={} principal={} reason={}", vol_path, principal, reason);
    }
}
