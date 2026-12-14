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
    // PATHAUTH3 (SR10257): the bytes come from the object the ACL was asked about (one resolution), never a re-resolve.
    let (st, b) = mt.read_as(path, who, off, cap, u64::MAX).map_err(|e| hide_absent(&mt, path, who, errno(e)))?;
    if st.kind == NodeKind::Dir {
        return Err(una_abi::EISDIR);
    }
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
    if unstamped_refuses(&mt, "path-write") {
        return una_abi::EACCES; // PATHAUTH3 (SR10257): fail closed — no ring-3 door acts on an unstamped root
    }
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

/// PATHAUTH2 (SR10257): a `-ENOENT` (PATHAUTH3: or `-ENOTDIR`) is said only to a caller who may READ (list) the nearest existing ancestor; anyone
/// else learns `-EACCES`, so another home's files are not an existence oracle. Every other errno passes through.
pub fn hide_absent(mt: &crate::fs::vfs::MountTable, path: &str, who: &str, e: i64) -> i64 {
    if (e != una_abi::ENOENT && e != una_abi::ENOTDIR) || who == crate::fs::vfs::KERNEL_PRINCIPAL { // PATHAUTH3: a file mid-path is the same oracle
        return e;
    }
    let at = pathauth_core::nearest_existing(path, |p| mt.stat(p).is_ok());
    if mt.open_read(at, who).is_ok() { e } else { una_abi::EACCES }
}

/// PATHAUTH3 (SR10257): the root fixture names the boot FAT's write / create posture admits — the EL0 test fixtures'
/// names in a test image (`witness` + `tests-at-boot`), NONE in a shipped image: no test name decides posture there.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub const FAT_FIXTURES: &[&str] = &pathauth_core::FIXTURE_LEAVES;
#[cfg(not(all(feature = "witness", feature = "tests-at-boot")))]
pub const FAT_FIXTURES: &[&str] = &[];

/// [`stamp_trees_once`]'s state: 0 not yet (or the last attempt failed), 1 running, 2 done.
static STAMP_STATE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// PATHAUTH2 (SR10257), FAIL-CLOSED since PATHAUTH3: stamp the kernel's own directories once per boot on a native root —
/// `pathauth_core::KERNEL_TREES` take `machine` (any other row replaced: a squatted `/home` on an old volume is taken
/// back; its homes are judged one by one at `ensure_home`), `/var/tmp` (the public scratch) is made and carries no
/// row, every row-less direct entry of `/var/log` takes `machine`, and a direct entry of `/var/log` carrying any OTHER
/// row (a program's plant) is held aside as `/var/log/.held-<name>-<k>` under its own rows, as a home squat is.
/// `Ok` = stamped (or not a native root: nothing to stamp). `Err(reason)` = NOT stamped; the state returns to "not
/// yet", so the next caller tries again, and every ring-3 mutating door refuses meanwhile ([`unstamped_refuses`]).
/// A caller that finds another stamper running WAITS for it (bounded; a stamper that never ends is `stamp-busy`).
/// Called before the kernel's first writes under the trees (bootwit, bootlog, the panic log, `ensure_home`) and by
/// every ring-3 mutating door — not from the per-verb table builder, which must touch no disk. Kernel authority.
pub fn stamp_trees_once(mt: &crate::fs::vfs::MountTable) -> Result<(), &'static str> {
    use core::sync::atomic::Ordering;
    #[allow(non_snake_case)]
    let STATE = &STAMP_STATE;
    if STATE.load(Ordering::Acquire) == 2 || !matches!(mt.volume_name("/"), Ok(v) if v == "native") {
        return Ok(());
    }
    let deadline = crate::arch::ticks() + 5_000;
    loop {
        match STATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(2) => return Ok(()),
            Err(_) => {
                if crate::arch::ticks() > deadline {
                    return Err("stamp-busy");
                }
                crate::arch::sched::yield_now(); // another caller is stamping: wait for it, never proceed past it
            }
        }
    }
    match stamp_trees(mt) {
        Ok((wrote, logs, held)) => {
            STATE.store(2, Ordering::Release);
            serial_println!("[pathauth] trees owner=machine dirs={} stamped={} scratch={} varlog_rows={} varlog_held={}", pathauth_core::KERNEL_TREES.len(), wrote, pathauth_core::PUBLIC_SCRATCH, logs, held);
            Ok(())
        }
        Err(r) => {
            STATE.store(0, Ordering::Release);
            serial_println!("[pathauth] trees NOT stamped reason={} (every ring-3 mutating door refuses until a stamp succeeds)", r);
            Err(r)
        }
    }
}

/// The stamp's body; every step that fails is the reason.
fn stamp_trees(mt: &crate::fs::vfs::MountTable) -> Result<(usize, usize, usize), &'static str> {
    use crate::fs::vfs::{AttrValue, NodeKind, VfsError, KERNEL_PRINCIPAL as K};
    let machine = || AttrValue::Str(alloc::string::String::from(pathauth_core::MACHINE_OWNER));
    let mut wrote = 0usize;
    for d in pathauth_core::KERNEL_TREES {
        if d != "/" && mt.stat(d).is_err() && mt.create(d, NodeKind::Dir, K).is_err() {
            return Err("tree-create");
        }
        let row = match mt.get_attr(d, "owner", K) {
            Ok(AttrValue::Str(s)) => Some(s),
            Ok(_) => None,
            Err(VfsError::Backend("no-attr")) => None,
            Err(_) => return Err("tree-row-read"),
        };
        if row.as_deref() != Some(pathauth_core::MACHINE_OWNER) {
            mt.set_attr(d, "owner", machine(), K).map_err(|_| "tree-row-write")?;
            wrote += 1;
        }
    }
    let scratch = pathauth_core::PUBLIC_SCRATCH;
    if mt.stat(scratch).is_err() && mt.create(scratch, NodeKind::Dir, K).is_err() {
        return Err("scratch-create");
    }
    match mt.remove_attr(scratch, "owner", K) {
        Ok(()) | Err(VfsError::Backend("no-attr")) => {}
        Err(_) => return Err("scratch-row"),
    }
    let (mut logs, mut held) = (0usize, 0usize);
    let ents = mt.read_dir("/var/log").map_err(|_| "varlog-list")?;
    if ents.len() > 512 {
        return Err("varlog-overflow");
    }
    for e in ents.iter() {
        if e.name.starts_with(".held-") {
            continue; // already held aside, under its own rows; the kernel never reads it
        }
        let p = alloc::format!("/var/log/{}", e.name);
        match mt.get_attr(&p, "owner", K) {
            Err(VfsError::Backend("no-attr")) => {
                mt.set_attr(&p, "owner", machine(), K).map_err(|_| "varlog-row-write")?;
                logs += 1;
            }
            Ok(AttrValue::Str(ref r)) if r == pathauth_core::MACHINE_OWNER => {}
            Ok(_) => {
                // a row that is not the kernel's: a program's plant. Held aside like a home squat, never adopted.
                let to = (0..100).map(|k| alloc::format!("/var/log/.held-{}-{}", e.name, k)).find(|t| mt.stat(t).is_err()).ok_or("varlog-hold-full")?;
                mt.rename(&p, &to, K).map_err(|_| "varlog-hold")?;
                serial_println!("[pathauth] varlog held={} to={} (a direct entry of /var/log with a row that is not the kernel's)", p, to);
                held += 1;
            }
            Err(_) => return Err("varlog-row-read"),
        }
    }
    Ok((wrote, logs, held))
}

/// PATHAUTH3 (SR10257): a ring-3 mutating door's first question. `true` = refuse (the trees are not stamped on this
/// native root), said once per door per boot as `[pathauth] door=<door> refused reason=unstamped:<why>`.
pub fn unstamped_refuses(mt: &crate::fs::vfs::MountTable, door: &'static str) -> bool {
    let Err(why) = stamp_trees_once(mt) else { return false };
    use core::sync::atomic::{AtomicU32, Ordering};
    static SAID: AtomicU32 = AtomicU32::new(0);
    let bit = match door { "path-write" => 1, "attr-set" => 2, "linux-exec" => 4, _ => 8 };
    if SAID.fetch_or(bit, Ordering::AcqRel) & bit == 0 {
        serial_println!("[pathauth] door={} refused reason=unstamped:{}", door, why);
    }
    true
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
/// PATHAUTH3 (SR10257): a refusal at a FAT door that is not a read — `[pathauth] boot-fat <op> refused path=<p>
/// principal=<who> reason=<r>`, once per op per boot.
pub fn say_refused_op(vol_path: &str, principal: &str, op: &'static str, reason: &'static str) {
    use core::sync::atomic::{AtomicU32, Ordering};
    static SAID: AtomicU32 = AtomicU32::new(0);
    let bit = match op { "open" => 1, "spawn" => 2, _ => 4 };
    if SAID.fetch_or(bit, Ordering::AcqRel) & bit == 0 {
        serial_println!("[pathauth] boot-fat {} refused path={} principal={} reason={}", op, vol_path, principal, reason);
    }
}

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
