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

/// `SYS_PATH_READ` as `who`: a listing (`PATH_R_LIST`) or up to `cap` bytes at `off`, over the live namespace.
fn read_as(path: &str, flags: u16, off: u64, cap: usize, who: &str) -> Result<(Vec<u8>, i64), i64> {
    let list = flags & una_abi::PATH_R_LIST != 0;
    if !list {
        if let Some(r) = probe_read(path, off, cap) {
            return r; // SONDE2 (SR105): the published depth frame, by name, before any volume walk
        }
    }
    #[cfg(feature = "selfdiag")]
    if !list && pathauth_core::public_face(path) {
        if let Some(b) = face_read(path, off, cap) {
            let k = b.len() as i64;
            return Ok((b, k)); // LUMENFAST (B507): a face the kernel holds, under the public font trees only
        }
    }
    read_in(&crate::fs::bootdisk::live_table(), path, flags, off, cap, who)
}

/// BLKBUSY (SR10274): [`read_as`]'s VFS body over `mt` (the fixture passes its own table).
pub(crate) fn read_in(mt: &crate::fs::vfs::MountTable, path: &str, flags: u16, off: u64, cap: usize, who: &str) -> Result<(Vec<u8>, i64), i64> {
    if flags & una_abi::PATH_R_LIST != 0 {
        let out = mt.list_window_as(path, who, off, cap).map_err(|e| hide_absent(mt, path, who, errno(e)))?; // MEMROOM (D1): never the whole directory
        let n = out.len() as i64;
        return Ok((out, n));
    }
    // PATHAUTH3 (SR10257): the bytes come from the object the ACL was asked about (one resolution), never a re-resolve.
    let (st, b) = mt.read_as(path, who, off, cap, u64::MAX).map_err(|e| hide_absent(mt, path, who, errno(e)))?;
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
    write_in(&crate::fs::bootdisk::live_table(), path, flags, off, data, who)
}

/// BLKBUSY (SR10274): [`write_as`] over `mt` (the fixture passes its own table).
pub(crate) fn write_in(mt: &crate::fs::vfs::MountTable, path: &str, flags: u16, off: u64, data: &[u8], who: &str) -> i64 {
    if !pathauth_core::path_ok(path, una_abi::PATH_IO_PATH_MAX) || data.len() > una_abi::PATH_IO_MAX {
        return una_abi::EINVAL;
    }
    // PATHAUTH2 (SR10257) 1e: AUTHORIZE FIRST, every sub-verb. Before anything is said about `path` (its kind, its size,
    // whether it exists) the caller must hold WRITE where the verb acts: the path when it exists, else its nearest
    // existing ancestor (where a create or MKDIRS lands). An unauthorized caller gets `-EACCES` whatever the path holds.
    // A device with no answer is not a refusal (BLKBUSY SR10274, READSIDE SR10244), for the rename's destination too: it is
    // `-EAGAIN`, from the asks themselves, and says nothing about the path.
    if let Err(e) = may_write(mt, path, who, Intent::Object) {
        return if crate::fs::vfs::is_busy(&e) { errno(e) } else { una_abi::EACCES };
    }
    if flags == una_abi::PATH_W_RENAME {
        // the destination's directory is asked too, before EEXIST / ENOENT can answer
        if let Err(e) = may_write(mt, core::str::from_utf8(data).unwrap_or("/"), who, Intent::Create) {
            return if crate::fs::vfs::is_busy(&e) { errno(e) } else { una_abi::EACCES };
        }
    }
    #[cfg(feature = "selfdiag")]
    face_forget(path); // LUMENFAST (B507): the file changes; the resident copy no longer stands for it
    if flags == una_abi::PATH_W_RENAME {
        #[cfg(feature = "selfdiag")]
        face_forget(core::str::from_utf8(data).unwrap_or(""));
        return crate::fs::vfs::ring3_rename(mt, path, off, data, who);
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
                Err(VfsError::NoSuchPath) => {
                    if let Err(e) = mt.create(d, NodeKind::Dir, who) {
                        return errno(e);
                    }
                }
                Err(e) => return errno(e), // BUSYKERNEL (SR10235): unreadable is not absent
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
            // BLKBUSY (SR10274): an existing file through the chain swap; `None` = no swap for this file or volume, truncate in place.
            Ok(_) => match crate::fs::vfs::swap_answer(&mt.replace(path, data, who, crate::fs::vfs::ReplaceOpts::default()), path, "pathwrite") {
                Some(Ok(())) => return data.len() as i64,
                Some(Err(e)) => return errno(e),
                None => mt.truncate(path, 0, who).map(|_| ()),
            },
            Err(VfsError::NoSuchPath) => mt.create(path, NodeKind::File, who).map(|_| ()),
            Err(e) => return errno(e), // READSIDE (SR10244) + BLKBUSY (SR10274): an unreadable or busy stat is not a missing file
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
        let e = match mt.write(path, off + done as u64, &data[done..], who) {
            Ok(0) => una_abi::EIO,
            Ok(w) => {
                done += w;
                continue;
            }
            Err(e) => errno(e),
        };
        if flags & una_abi::PATH_W_TRUNC != 0 {
            // READSIDE (SR10244): the old bytes are gone (truncated in place, or the file is new). Said here, and ring 3
            // reports a refused TRUNC write as "the file may be cut", never "kept".
            serial_println!("[pathwrite] path={} TRUNC write refused at {} errno={} after the truncate: the file may be cut", path, done, e);
        }
        return e;
    }
    done as i64
}

/// PATHAUTH2 (SR10257): does `who` hold WRITE at `path` — the path itself when it exists, else its nearest existing
/// ancestor (`pathauth_core::nearest_existing`)? The volume's own write posture answers (`MountTable::authorize_write`:
/// the machine-store and kernel-record wall, then the backend's ACL).
pub fn may_write_at(mt: &crate::fs::vfs::MountTable, path: &str, who: &str, intent: Intent) -> bool {
    may_write(mt, path, who, intent).is_ok()
}

/// [`may_write_at`] with the refusal's reason. A busy answer to any `stat` it asks is the answer: taken for "absent" it
/// moved the question to an ancestor, another object (join review 4, SR10256).
pub fn may_write(mt: &crate::fs::vfs::MountTable, path: &str, who: &str, intent: Intent) -> Result<(), crate::fs::vfs::VfsError> {
    // The kernel's folders are made and stamped before anybody looks which folder is there: else the first write of a boot asks
    // about the folder above the one it is meant for, which is the kernel's by the time of the answer.
    if who != crate::fs::vfs::KERNEL_PRINCIPAL && unstamped_refuses(mt) {
        return Err(crate::fs::vfs::VfsError::Denied);
    }
    let mut busy = None;
    let mut there = |p: &str| match mt.stat(p) {
        Ok(_) => true,
        Err(e) if crate::fs::vfs::is_busy(&e) => {
            busy = Some(e);
            true // stop here: the answer below is the busy one
        }
        Err(_) => false,
    };
    // PATHAUTH3 R2.1 (SR10269): what the verb does there. An existing object of an `Object` verb is Modified; an
    // absent one (or a `Create`'s parent) is Entered at the nearest existing ancestor.
    let (at, want) = match intent {
        Intent::Object if there(path) => (path, pathauth_core::Want::Modify),
        Intent::Object => (pathauth_core::nearest_existing(path, &mut there), pathauth_core::Want::Enter),
        Intent::Create => (pathauth_core::nearest_existing(parent_of(path), &mut there), pathauth_core::Want::Enter),
    };
    match busy {
        Some(e) => Err(e),
        None => mt.authorize_write(at, who, want),
    }
}

/// PATHAUTH3 R2.1 (SR10269): the intent a door's authorize-first question carries to [`may_write_at`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    /// The verb acts on the path itself (write, truncate, unlink, the source of a rename, access W_OK).
    Object,
    /// The verb makes a new name at the path (mkdir, the destination of a rename).
    Create,
}

/// The parent of an absolute path (`/` for a root-level name).
fn parent_of(path: &str) -> &str {
    let t = path.trim_end_matches('/');
    match t.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &t[..i],
    }
}

/// PATHAUTH2 (SR10257): a `-ENOENT` (PATHAUTH3: or `-ENOTDIR`) is said only to a caller who may READ (list) the nearest existing ancestor; anyone
/// else learns `-EACCES`, so another home's files are not an existence oracle. Every other errno passes through.
pub fn hide_absent(mt: &crate::fs::vfs::MountTable, path: &str, who: &str, e: i64) -> i64 {
    absent(mt, path, who, e).0
}

/// [`hide_absent`], and whether the path goes through a file (`false` where the answer is a refusal).
pub fn absent(mt: &crate::fs::vfs::MountTable, path: &str, who: &str, e: i64) -> (i64, bool) {
    if (e != una_abi::ENOENT && e != una_abi::ENOTDIR) || who == crate::fs::vfs::KERNEL_PRINCIPAL { // PATHAUTH3: a file mid-path is the same oracle
        return (e, false);
    }
    let mut busy = false; // a busy ancestor is not an absent one: a farther, readable one must not answer for it
    let at = pathauth_core::nearest_existing(path, |p| match crate::fs::diskwait::run(|| mt.stat(p)) {
        Ok(_) => true,
        Err(e) => {
            busy = crate::fs::vfs::is_busy(&e);
            busy
        }
    });
    if busy {
        return (una_abi::EAGAIN, false);
    }
    match crate::fs::diskwait::run(|| mt.open_read(at, who)) {
        Ok(st) => (e, st.kind == crate::fs::vfs::NodeKind::File && at.trim_end_matches('/') != path.trim_end_matches('/')),
        Err(b) if crate::fs::vfs::is_busy(&b) => (una_abi::EAGAIN, false), // a busy disk is not a refusal
        Err(_) => (una_abi::EACCES, false),
    }
}

/// PATHAUTH3 (SR10257): the root fixture names the boot FAT's write / create posture admits — the EL0 test fixtures'
/// names in a test image (`witness` + `tests-at-boot`), NONE in a shipped image: no test name decides posture there.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub const FAT_FIXTURES: &[&str] = &pathauth_core::FIXTURE_LEAVES;
#[cfg(not(all(feature = "witness", feature = "tests-at-boot")))]
pub const FAT_FIXTURES: &[&str] = &[];

/// Did anybody ask yet, this boot, for the kernel's folders to be made and stamped?
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
pub fn stamp_asked() -> bool {
    STAMP_STATE.load(core::sync::atomic::Ordering::Acquire) != 0
}

/// [`stamp_trees_once`]'s state: 0 not yet, 1 running, 2 done, 3 FAILED — latched for the boot (PATHAUTH3 rev1).
static STAMP_STATE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// The latched failure's reason, an index into [`STAMP_WHY`].
static STAMP_WHY_IX: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// Every reason a stamp can fail with (bounded, kernel-built).
const STAMP_WHY: [&str; 14] = [
    "unknown", "tree-create", "tree-row-read", "tree-row-write", "scratch-create", "scratch-row", "varlog-create",
    "varlog-row-write", "hold-full", "forced", "tree-stat", "varlog-list", "varlog-hold", "scratch-hold",
];
/// PATHAUTH3 rev2: the glass notices of trees held aside, until the glass takes them.
static HELD_NOTES: crate::sync::Mutex<alloc::vec::Vec<alloc::string::String>> = crate::sync::Mutex::new(alloc::vec::Vec::new());
static HELD_PENDING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// How many times the stamp's body ran this boot (the latch's evidence: one attempt, never one per call).
static STAMP_RUNS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// `tests pathauth`'s forced-failure leg (test images only): the next stamp fails with `forced`.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
static STAMP_FORCE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// PATHAUTH2 (SR10257), FAIL-CLOSED and SELF-HEALING since PATHAUTH3: stamp the kernel's own directories once per boot
/// on a native root — `pathauth_core::KERNEL_TREES` take `machine` (any other row replaced), `/var/tmp` (the public
/// scratch) is made and carries no row, every row-less direct entry of `/var/log` takes `machine`, and a direct entry of
/// `/var/log` carrying any OTHER row (a program's plant) is held aside as `/var/log/.held-<k>` under its own rows (the
/// held name is built by the kernel, never from the plant's name). What is already on disk never locks the machine:
/// a kernel tree that is not a directory, a `/var/log` that cannot be listed or holds more than 512 entries, or a
/// `/var/log` with no free held name, is itself renamed aside to `/.held-<tree>-<k>` and made fresh.
/// THE FIRST CALL is a named boot step (`[boot] step=tree-stamp`, `users::boot80_root_and_seed`, right after the
/// root's first bind, both arches, every `login` build); later callers find it done. `Err` LATCHES for the boot: one
/// attempt, one line `[pathauth] trees NOT stamped reason=…`, and every ring-3 mutating verb refuses
/// ([`unstamped_refuses`], asked in `MountTable`'s path wall). A caller that finds the stamp running waits for it,
/// bounded at 5000 ms of `arch::ms()` (then `stamp-busy`, a refusal for that call only).
pub fn stamp_trees_once(mt: &crate::fs::vfs::MountTable) -> Result<(), &'static str> {
    use core::sync::atomic::Ordering;
    #[allow(non_snake_case)]
    let STATE = &STAMP_STATE;
    match STATE.load(Ordering::Acquire) {
        2 => {
            if HELD_PENDING.load(Ordering::Relaxed) {
                post_held_notes(); // a tree held at boot is said on the glass once the glass takes it
            }
            return Ok(());
        }
        3 => return Err(STAMP_WHY[STAMP_WHY_IX.load(Ordering::Acquire) as usize % STAMP_WHY.len()]),
        _ => {}
    }
    if !matches!(mt.volume_name("/"), Ok(v) if v == "native") {
        return Ok(());
    }
    let deadline = crate::arch::ms() + 5_000;
    loop {
        match STATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(2) => return Ok(()),
            Err(3) => return Err(STAMP_WHY[STAMP_WHY_IX.load(Ordering::Acquire) as usize % STAMP_WHY.len()]),
            Err(_) => {
                if crate::arch::ms() > deadline {
                    return Err("stamp-busy");
                }
                crate::arch::sched::yield_now(); // another caller is stamping: wait for it, never proceed past it
            }
        }
    }
    STAMP_RUNS.fetch_add(1, Ordering::AcqRel);
    // PATHAUTH3 rev3: a failure the disk gave no answer for is retried twice (a short wait between), inside the waiters'
    // 5000 ms bound; a failure that comes from what is on the disk latches at once (`pathauth_core::stamp_fail_class`).
    let t0 = crate::arch::ms();
    let mut tries = 0u32;
    let res = loop {
        STAMP_MOUNT_ERR.store(false, Ordering::Release);
        let r = stamp_trees(mt);
        let Err(why) = r else { break r };
        let class = pathauth_core::stamp_fail_class(why, STAMP_MOUNT_ERR.load(Ordering::Acquire));
        STAMP_NOANSWER.store(class == pathauth_core::StampFail::NoAnswer, Ordering::Release);
        if class == pathauth_core::StampFail::OnDisk || tries >= 2 || crate::arch::ms().saturating_sub(t0) > 3_000 {
            break r;
        }
        tries += 1;
        serial_println!("[pathauth] trees stamp no-answer reason={} retry={} (the disk gave no answer; asked again)", why, tries);
        let until = crate::arch::ms() + 150;
        let mut spins = 0u32;
        while crate::arch::ms() < until && spins < 1_000_000 {
            crate::arch::sched::yield_now();
            spins += 1;
        }
    };
    match res {
        Ok((wrote, logs, held, healed)) => {
            STATE.store(2, Ordering::Release);
            serial_println!("[pathauth] trees owner=machine dirs={} stamped={} scratch={} varlog_rows={} varlog_held={} healed={}", pathauth_core::KERNEL_TREES.len(), wrote, pathauth_core::PUBLIC_SCRATCH, logs, held, healed);
            #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
            crate::fs::tempdir::drop_old(mt); // no caller waits for the stamp any more
            Ok(())
        }
        Err(r) => {
            let ix = STAMP_WHY.iter().position(|w| *w == r).unwrap_or(0);
            STAMP_WHY_IX.store(ix as u8, Ordering::Release);
            STATE.store(3, Ordering::Release);
            serial_println!("[pathauth] trees NOT stamped reason={} latched=boot (every ring-3 write refuses until the next boot)", r);
            Err(r)
        }
    }
}

/// Rename the kernel tree `d` aside to `/.held-<tag>-<k>` (kernel-built, bounded) and make it fresh, at kernel authority.
fn hold_tree(mt: &crate::fs::vfs::MountTable, d: &str, tag: &str) -> Result<(), &'static str> {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as K};
    let to = (0..100).map(|k| alloc::format!("/.held-{}-{}", tag, k)).find(|t| mt.stat(t).is_err()).ok_or("hold-full")?;
    hold_move(mt, d, &to).map_err(|e| { stamp_seen(&e); "hold-full" })?;
    serial_println!("[pathauth] tree held={} to={} (what was on disk could not be stamped; a fresh one is made)", d, to);
    mt.create(d, NodeKind::Dir, K).map_err(|e| { stamp_seen(&e); "tree-create" })?;
    note_held(d, &to);
    Ok(())
}

/// Queue the glass notice naming a held tree (and post it now if the glass takes it).
fn note_held(_d: &str, _to: &str) {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        if let Some(mut g) = HELD_NOTES.try_lock() {
            g.push(pathauth_core::SYSTEM_ASIDE.text.replace(pathauth_core::SYSTEM_ASIDE.fill.0, _to));
        }
        HELD_PENDING.store(true, core::sync::atomic::Ordering::Release);
        post_held_notes();
    }
}

/// Post every pending held-tree notice the glass takes; the rest wait for the next call.
fn post_held_notes() {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    if let Some(mut g) = HELD_NOTES.try_lock() {
        g.retain(|m| !notice_kept(0, pathauth_core::SYSTEM_ASIDE.title.as_bytes(), m.as_bytes()));
        HELD_PENDING.store(!g.is_empty(), core::sync::atomic::Ordering::Release);
    }
}

/// Make `d` a directory, healing ONLY on positive evidence (`pathauth_core::tree_act`): absent → create; the volume
/// answered "exists, not a directory" → hold it aside and create; a stat with no answer (a mount error, busy — it
/// arrives as `Backend`) → latch, never a rename.
fn ensure_tree_dir(mt: &crate::fs::vfs::MountTable, d: &str, tag: &str, healed: &mut usize) -> Result<(), &'static str> {
    use crate::fs::vfs::{NodeKind, VfsError, KERNEL_PRINCIPAL as K};
    use pathauth_core::{TreeAct, TreeFound};
    let found = match mt.stat(d) {
        Ok(st) if st.kind == NodeKind::Dir => TreeFound::Dir,
        Ok(_) => TreeFound::NotDir,
        Err(VfsError::NoSuchPath) => TreeFound::Absent,
        Err(e) => { stamp_seen(&e); TreeFound::Unreadable }
    };
    match pathauth_core::tree_act(found) {
        TreeAct::Keep => Ok(()),
        TreeAct::Create => mt.create(d, NodeKind::Dir, K).map(|_| ()).map_err(|e| { stamp_seen(&e); "tree-create" }),
        TreeAct::Hold => {
            *healed += 1;
            hold_tree(mt, d, tag)
        }
        TreeAct::Latch => Err("tree-stat"),
    }
}

/// PATHAUTH3 R2.1 (SR10269): the Linux programs' public scratch folder (a scratch tree, made by the stamp).
pub const SCRATCH_LINUX: &str = "/var/tmp/linux";

/// PATHAUTH3 rev3: a step of the current stamp attempt met the volume's mount error (`Backend("unafs-mount")`).
static STAMP_MOUNT_ERR: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// PATHAUTH3 rev3: the latched failure is of the "no answer" class (the glass says "could not be checked").
static STAMP_NOANSWER: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Note a mount error seen by a stamp step (then the attempt's failure is "no answer", whatever step it was).
fn stamp_seen(e: &crate::fs::vfs::VfsError) {
    if *e == crate::fs::vfs::VfsError::Backend("unafs-mount") || crate::fs::vfs::is_busy(e) {
        STAMP_MOUNT_ERR.store(true, core::sync::atomic::Ordering::Release);
    }
}

/// The stamp's body; every step that cannot be healed is the reason.
fn stamp_trees(mt: &crate::fs::vfs::MountTable) -> Result<(usize, usize, usize, usize), &'static str> {
    use crate::fs::vfs::{AttrValue, VfsError, KERNEL_PRINCIPAL as K};
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    if STAMP_FORCE.load(core::sync::atomic::Ordering::Acquire) {
        return Err("forced");
    }
    let machine = || AttrValue::Str(alloc::string::String::from(pathauth_core::MACHINE_OWNER));
    let (mut wrote, mut healed) = (0usize, 0usize);
    for d in pathauth_core::KERNEL_TREES {
        if d != "/" {
            let tag = match d { "/home" => "home", "/var" => "var", "/var/log" => "varlog", _ => "tree" };
            ensure_tree_dir(mt, d, tag, &mut healed)?;
        }
        let row = match mt.get_attr(d, "owner", K) {
            Ok(AttrValue::Str(s)) => Some(s),
            Ok(_) => None,
            Err(VfsError::Backend("no-attr")) => None,
            Err(e) => { stamp_seen(&e); return Err("tree-row-read") }
        };
        if row.as_deref() != Some(pathauth_core::MACHINE_OWNER) {
            mt.set_attr(d, "owner", machine(), K).map_err(|e| { stamp_seen(&e); "tree-row-write" })?;
            wrote += 1;
        }
    }
    // PATHAUTH3 R2.1 (SR10269): the public scratch trees carry the `scratch` row (anyone enters, only an entry's
    // owner takes it out, only the kernel changes the directory). Another row there is a squat (C9): the tree is held
    // aside at kernel authority and made fresh with `scratch` (never overwritten in place).
    for (d, tag) in [(pathauth_core::PUBLIC_SCRATCH, "vartmp"), (SCRATCH_LINUX, "linux")] {
        ensure_tree_dir(mt, d, tag, &mut healed).map_err(|_| "scratch-create")?;
        let row = match mt.get_attr(d, "owner", K) {
            Ok(AttrValue::Str(s)) => Some(s),
            Ok(_) => Some(alloc::string::String::new()), // a row of another type is not `scratch`
            Err(VfsError::Backend("no-attr")) => None,
            Err(e) => { stamp_seen(&e); return Err("scratch-row") }
        };
        match row.as_deref() {
            Some(pathauth_core::SCRATCH_OWNER) => continue,
            None => {}
            Some(_) => {
                healed += 1;
                if d == SCRATCH_LINUX {
                    let to = (0..100).map(|k| alloc::format!("/var/tmp/.held-linux-{}", k)).find(|t| mt.stat(t).is_err()).ok_or("scratch-hold")?;
                    hold_move(mt, d, &to).map_err(|e| { stamp_seen(&e); "scratch-hold" })?;
                    serial_println!("[pathauth] tree held={} to={} (a scratch tree under another row; a fresh one is made)", d, to);
                    mt.create(d, crate::fs::vfs::NodeKind::Dir, K).map_err(|e| { stamp_seen(&e); "scratch-create" })?;
                    note_held(d, &to);
                } else {
                    hold_tree(mt, d, tag).map_err(|_| "scratch-hold")?; // `/var/tmp` cannot be held inside itself: beside the other trees
                }
            }
        }
        mt.set_attr(d, "owner", AttrValue::Str(alloc::string::String::from(pathauth_core::SCRATCH_OWNER)), K).map_err(|e| { stamp_seen(&e); "scratch-row" })?;
        wrote += 1;
    }
    // PATHAUTH3 R2.5 (SR10269): the native orphan directory — kernel-owned, emptied whole at every boot (an orphan's
    // last holder died with the previous boot). Not a stamp failure when it cannot be made: a pinned unlink then
    // answers busy (`[openobj] unlink busy`), nothing else changes.
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if mt.volume_id("/var").ok().flatten() == Some(crate::fs::vfs::NATIVE_VOL) {
        orphans_ready(mt);
        crate::fs::tempdir::boot_step(mt, None); // NATIVEFILE: every principal's temporary folder starts empty
        seal_held_trees(mt); // HELDHOME (SR10305): the ones an earlier kernel held without a seal
        #[cfg(all(feature = "login", feature = "unafs"))]
        crate::fs::heldhome::seal_older(mt); // HELDHOME (SR10305)
    }
    // `/var/log`: a listing that fails or overflows is healed by holding the whole directory aside (a fresh one is
    // `machine`); then each direct entry: row-less → `machine`; another row → held as `.held-<k>`; no free held name →
    // the whole directory is held aside.
    let listed = mt.read_dir("/var/log");
    let ents = match pathauth_core::varlog_act(listed.as_ref().ok().map(|e| e.len()), 512) {
        pathauth_core::TreeAct::Keep => listed.unwrap_or_default(),
        pathauth_core::TreeAct::Hold => {
            healed += 1;
            hold_tree(mt, "/var/log", "varlog").map_err(|_| "varlog-create")?;
            mt.set_attr("/var/log", "owner", machine(), K).map_err(|e| { stamp_seen(&e); "varlog-row-write" })?;
            alloc::vec::Vec::new()
        }
        _ => return Err("varlog-list"), // not listed: no evidence, so no rename — latch
    };
    let (mut logs, mut held) = (0usize, 0usize);
    for e in ents.iter() {
        if e.name.starts_with(".held-") {
            continue; // already held aside, under its own rows; only the kernel makes this name in `/var/log`
        }
        let p = alloc::format!("/var/log/{}", e.name);
        let plant = match mt.get_attr(&p, "owner", K) {
            Err(VfsError::Backend("no-attr")) => {
                if mt.set_attr(&p, "owner", machine(), K).is_ok() { logs += 1; false } else { true }
            }
            Ok(AttrValue::Str(ref r)) if r == pathauth_core::MACHINE_OWNER => false,
            _ => true, // another row, or a row that cannot be read or written: not the kernel's
        };
        if plant {
            let moved = (0..512).map(|k| alloc::format!("/var/log/.held-{}", k)).find(|t| mt.stat(t).is_err()).map(|to| (mt.rename(&p, &to, K).is_ok(), to));
            match moved {
                Some((true, to)) => {
                    serial_println!("[pathauth] varlog held={} to={} (a direct entry of /var/log that is not the kernel's)", p, to);
                    held += 1;
                }
                Some((false, _)) => return Err("varlog-hold"), // the rename had no answer: latch, never move the directory
                None => {
                    healed += 1;
                    hold_tree(mt, "/var/log", "varlog").map_err(|_| "varlog-create")?;
                    mt.set_attr("/var/log", "owner", machine(), K).map_err(|e| { stamp_seen(&e); "varlog-row-write" })?;
                    break;
                }
            }
        }
    }
    Ok((wrote, logs, held, healed))
}

/// PATHAUTH3 (SR10257): the one question `MountTable`'s path wall asks for every non-kernel mutating verb. `true` =
/// refuse: the trees are not stamped on this native root (latched failure, or a stamp still running past its wait).
/// The first refusal of the boot is shown on the glass once (a "Storage read-only" error notice — the same alert surface
/// as `dialog::refused_by`, but not remembered across boots: a disk that fails the stamp every boot says so every boot).
pub fn unstamped_refuses(mt: &crate::fs::vfs::MountTable) -> bool {
    let Err(why) = stamp_trees_once(mt) else { return false };
    if why == "stamp-busy" {
        return true; // a stamp still running past its wait: refused for this call only, and the one notice is not spent
    }
    use core::sync::atomic::{AtomicBool, Ordering};
    static SHOWN: AtomicBool = AtomicBool::new(false);
    static SAID: AtomicBool = AtomicBool::new(false);
    // PATHAUTH3 rev2: the notice is spent only when the glass TOOK it; until then each refusal tries again.
    let shown = SHOWN.load(Ordering::Acquire) || (show_unstamped() && { SHOWN.store(true, Ordering::Release); true });
    if !SAID.swap(true, Ordering::AcqRel) {
        serial_println!("[pathauth] write refused reason=unstamped:{} notice={} (said once per boot; the notice retries until the glass takes it)", why, if shown { "posted" } else { "pending" });
    }
    true
}

/// The on-screen words of a latched stamp failure. `true` = queued for the glass.
fn show_unstamped() -> bool {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        if STAMP_NOANSWER.load(core::sync::atomic::Ordering::Acquire) {
            return notice_kept(0, b"Storage read-only", b"Files cannot be saved. The system's folders could not be checked at startup. Restart.");
        }
        return notice_kept(0, b"Storage read-only", b"Files cannot be saved. The system's folders could not be secured at startup.\nRestart; if this repeats, the disk needs repair.");
    }
    #[allow(unreachable_code)]
    false
}

/// `tests pathauth`'s forced stamp-failure leg (test images only): with the trees unstamped and the next stamp forced
/// to fail, two ring-3 mutations in a row. Returns `(first_refused, second_refused, stamp_runs, notice_said)`: the latch
/// means ONE stamp run for both calls; afterwards the boot's real state is restored (the stamp done).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn forced_latch_leg(mt: &crate::fs::vfs::MountTable) -> (bool, bool, u32, bool) {
    use core::sync::atomic::Ordering;
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as K};
    let was = STAMP_STATE.load(Ordering::Acquire);
    STAMP_FORCE.store(true, Ordering::Release);
    STAMP_STATE.store(0, Ordering::Release);
    let runs0 = STAMP_RUNS.load(Ordering::Acquire);
    let p1 = "/var/tmp/pawit-latch-a";
    let p2 = "/var/tmp/pawit-latch-b";
    let r1 = mt.create(p1, NodeKind::File, "anon");
    let r2 = mt.create(p2, NodeKind::File, "anon");
    let runs = STAMP_RUNS.load(Ordering::Acquire) - runs0;
    let said = STAMP_STATE.load(Ordering::Acquire) == 3;
    STAMP_FORCE.store(false, Ordering::Release);
    STAMP_STATE.store(was, Ordering::Release);
    let _ = mt.unlink(p1, K);
    let _ = mt.unlink(p2, K);
    (r1.is_err(), r2.is_err(), runs, said)
}

/// PATHAUTH2 (SR10257): the logged-in person's principal, `user:<name>#<uid>` (the never-reissued uid), or `None`
/// with no session — what the kernel acts AS when it acts for the person at the glass (the panic log viewer, the Trash).
/// QUARRYPRINCIPAL C1 (SR10298): from the users store's own record of the session, so every build with `login` answers
/// (it read the arch's copy, which QEMU virt without ring 3 does not have).
pub fn session_principal() -> Option<alloc::string::String> {
    #[cfg(feature = "login")]
    {
        let mut b = [0u8; crate::fs::users::NAME_MAX];
        let n = crate::fs::users::whoami(&mut b)?;
        let name = core::str::from_utf8(&b[..n]).ok()?;
        let uid = crate::fs::users::session_uid()?; // HELDHOME (SR10305): never the table's lock, see `session_uid`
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

/// PATHAUTH3 R2.5 (SR10269): make `/var/orphans` (owner `kernel`) and empty it; arm the pinned unlink on success.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn orphans_ready(mt: &crate::fs::vfs::MountTable) {
    use crate::fs::openobj::{ORPHANS, ORPHANS_READY};
    use crate::fs::vfs::{AttrValue, NodeKind, KERNEL_PRINCIPAL as K};
    let made = match mt.stat(ORPHANS) {
        Ok(s) if s.kind == NodeKind::Dir => Ok(()),
        Ok(_) => Err("not-a-directory"),
        Err(_) => mt.create(ORPHANS, NodeKind::Dir, K).map(|_| ()).map_err(|_| "create"),
    };
    let rowed = made.and_then(|_| match mt.get_attr(ORPHANS, "owner", K) {
        Ok(AttrValue::Str(s)) if s == K => Ok(()),
        _ => mt.set_attr(ORPHANS, "owner", AttrValue::Str(alloc::string::String::from(K)), K).map_err(|_| "row"),
    });
    let emptied = rowed.and_then(|_| {
        let ents = mt.read_dir(ORPHANS).map_err(|_| "list")?;
        // one that is open now lost its name in this boot, before this sweep: its last close frees it (SR10927)
        let held = |name: &str| u64::from_str_radix(name, 16).is_ok_and(|id| crate::fs::openobj::native_pins(id).0 != 0);
        let ents: alloc::vec::Vec<_> = ents.into_iter().filter(|e| !held(&e.name)).collect();
        let n = ents.len();
        let gone = ents.iter().filter(|e| mt.unlink(&alloc::format!("{}/{}", ORPHANS, e.name), K).is_ok()).count();
        if gone == n { Ok(n) } else { Err("empty") }
    });
    match emptied {
        Ok(n) => {
            ORPHANS_READY.store(true, core::sync::atomic::Ordering::Release);
            serial_println!("[openobj] orphans ready emptied={}", n);
        }
        Err(why) => serial_println!("[openobj] orphans unavailable reason={} (an unlink of an open file answers busy)", why),
    }
}

// =====================================================================================================================
// Review c10cdcc19 B2 (LEDGER SR10269) — a boot-FAT home the HOMEUID judge could not decide is not granted by name.
// =====================================================================================================================

/// The principal whose boot-FAT home the judge could not decide at this session's login (`None`: decided, or no
/// session). Set and cleared by `users::login` / `users::logout`.
static HOME_UNVERIFIED: crate::sync::Mutex<Option<alloc::string::String>> = crate::sync::Mutex::new(None);

/// Mark (`Some`) or clear (`None`) the session principal whose home is unverified.
pub fn home_unverified_set(p: Option<alloc::string::String>) {
    crate::arch::without_interrupts(|| *HOME_UNVERIFIED.lock() = p);
}

/// Is `principal`'s boot-FAT home unverified this session?
pub fn home_unverified(principal: &str) -> bool {
    crate::arch::without_interrupts(|| HOME_UNVERIFIED.lock().as_deref() == Some(principal))
}

/// Every boot-FAT verdict passes here: an `own-home` grant for an unverified home becomes a refusal. So does one for a
/// principal whose session ended (review dfa26850e C2): logout clears the unverified mark, and a program of the closed
/// session that is still running must not get by name a home the judge never decided.
pub fn home_gate(v: pathauth_core::Verdict, principal: &str) -> pathauth_core::Verdict {
    pathauth_core::home_unverified_gate(v, home_unverified(principal) || session_ended(principal))
}

/// Has `principal`'s session ended, with no new one since (x86 with `linuxabi`: the only programs that can outlive it)?
fn session_ended(principal: &str) -> bool {
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    return crate::arch::linuxabi::principal_over(principal); // F57 (SR10509): not while its programs still write their pages
    #[cfg(not(all(target_arch = "x86_64", feature = "linuxabi")))]
    {
        let _ = principal;
        false
    }
}

// =====================================================================================================================
// Review c10cdcc19 C2 (LEDGER SR10269) — a Doubt refusal is said in words, not only as "permission denied".
// =====================================================================================================================

/// The words (`pathauth_core::notice_fits` holds that they fit the dialog).
const DOUBT: pathauth_core::Notice = pathauth_core::FILE_CLOSED;

/// The tasks a listing or search is running on (each asks every entry): a Doubt met there hides the entry and is not said.
/// By task (SR10692): one count for the machine let any program's listing silence the notice of another's refused open.
/// 0 = free. With every place taken a listing holds none, and a Doubt in it is said: too much, never too little.
static DOUBT_QUIET: [core::sync::atomic::AtomicU64; 32] = [const { core::sync::atomic::AtomicU64::new(0) }; 32];

/// The asking task, never 0. The boot before the first task counts as one.
fn quiet_me() -> u64 {
    crate::arch::sched::current_id().map_or(u64::MAX, |id| id.wrapping_add(1).max(1))
}

/// Held by a listing or search filter while it asks about its entries.
pub struct QuietDoubts(Option<usize>);

impl QuietDoubts {
    pub fn hold() -> Self {
        use core::sync::atomic::Ordering::{AcqRel, Relaxed};
        let me = quiet_me();
        QuietDoubts(DOUBT_QUIET.iter().position(|s| s.compare_exchange(0, me, AcqRel, Relaxed).is_ok()))
    }
}

impl Drop for QuietDoubts {
    fn drop(&mut self) {
        if let Some(i) = self.0 {
            DOUBT_QUIET[i].store(0, core::sync::atomic::Ordering::Release);
        }
    }
}

/// The last few objects a Doubt was said for (each said once per boot; a program retrying does not flood the glass).
static DOUBT_SAID: crate::sync::Mutex<[u64; 16]> = crate::sync::Mutex::new([0; 16]);

/// A non-kernel principal was refused object `id` because its row could not be decided: one serial line and one
/// notice on the glass, once per object per boot (the last 16 objects remembered).
pub fn say_doubt(id: u64, principal: &str) {
    if principal == crate::fs::vfs::KERNEL_PRINCIPAL || { let me = quiet_me(); DOUBT_QUIET.iter().any(|s| s.load(core::sync::atomic::Ordering::Acquire) == me) } {
        return; // a listing or a search only asks what may be shown: nobody tried to open the file
    }
    let first = crate::arch::without_interrupts(|| {
        let mut g = DOUBT_SAID.lock();
        if g.contains(&id) {
            return false;
        }
        g.rotate_right(1);
        g[0] = id;
        true
    });
    if first {
        serial_println!("[pathauth] doubt said id={} principal={} notice=\"{}\"", id, principal, DOUBT.title);
        #[cfg(feature = "login")]
        let who = crate::fs::users::session_uid().map_or(0, |u| u + 1);
        #[cfg(not(feature = "login"))]
        let who = 0;
        notice_kept(who, DOUBT.title.as_bytes(), DOUBT.text.as_bytes());
    }
}

/// The witness's `doubt-said-on-open` leg: was the notice raised for object `id`?
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_doubt_said(id: u64) -> bool {
    crate::arch::without_interrupts(|| DOUBT_SAID.lock().contains(&id))
}

// =====================================================================================================================
// PATHWALL (LEDGER SR10311) — what the door asks of the screen, by registration (JOINHOOK's shape, SR10295): the kernel
// names no app. The dialog registers its notice on its service pass; the text engine registers its face cache when it
// first keeps a face. With nobody registered a notice is "not taken" (its caller retries) and no face is resident.
// =====================================================================================================================
use core::sync::atomic::AtomicPtr;

type Notice = fn(&[u8], &[u8]) -> bool;
static NOTICE: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());
type NoticeKept = fn(u32, &[u8], &[u8]) -> bool;
static NOTICE_KEPT: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());
type Withdraw = fn(&[u8]);
static WITHDRAW: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// Register the notice poster and its withdrawal (idempotent; three stores).
pub fn on_notice(f: Notice, k: NoticeKept, w: Withdraw) {
    NOTICE_KEPT.store(k as *mut (), core::sync::atomic::Ordering::Release);
    WITHDRAW.store(w as *mut (), core::sync::atomic::Ordering::Release);
    NOTICE.store(f as *mut (), core::sync::atomic::Ordering::Release);
}

/// UNWINDPOISON (SR10338): the notice titled `title` is no longer true: take it off the glass.
pub(crate) fn notice_over(title: &[u8]) {
    let p = WITHDRAW.load(core::sync::atomic::Ordering::Acquire);
    if !p.is_null() {
        // SAFETY: the only store is `on_notice`'s, of a `Withdraw`.
        let f: Withdraw = unsafe { core::mem::transmute(p) };
        f(title)
    }
}

/// Post `title` / `text`; `true` = the glass took it.
#[allow(dead_code)] // no caller on a build without a desktop
pub(crate) fn notice(title: &[u8], text: &[u8]) -> bool {
    let p = NOTICE.load(core::sync::atomic::Ordering::Acquire);
    if p.is_null() {
        return false;
    }
    // SAFETY: the only store is `on_notice`'s, of a `Notice`.
    let f: Notice = unsafe { core::mem::transmute(p) };
    f(title, text)
}

/// [`notice`] for what is said once a boot or once ever: Log Out keeps it for `who` (a session's key; 0 = whoever logs in
/// next) until it is answered (`dialog::notice_kept`).
#[allow(dead_code)] // no caller on a build without a desktop
pub(crate) fn notice_kept(who: u32, title: &[u8], text: &[u8]) -> bool {
    let p = NOTICE_KEPT.load(core::sync::atomic::Ordering::Acquire);
    if p.is_null() {
        return false;
    }
    // SAFETY: the only store is `on_notice`'s, of a `NoticeKept`.
    let f: NoticeKept = unsafe { core::mem::transmute(p) };
    f(who, title, text)
}

#[cfg(feature = "selfdiag")]
type FaceRead = fn(&str, u64, usize) -> Option<Vec<u8>>;
#[cfg(feature = "selfdiag")]
static FACE_READ: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());
#[cfg(feature = "selfdiag")]
static FACE_FORGET: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// Register the resident-face pair (idempotent; atomics only), before the first face is kept.
#[cfg(feature = "selfdiag")]
pub fn on_faces(read: FaceRead, forget: fn(&str)) {
    FACE_FORGET.store(forget as *mut (), core::sync::atomic::Ordering::Release);
    FACE_READ.store(read as *mut (), core::sync::atomic::Ordering::Release);
}

#[cfg(feature = "selfdiag")]
fn face_read(path: &str, off: u64, cap: usize) -> Option<Vec<u8>> {
    let p = FACE_READ.load(core::sync::atomic::Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    // SAFETY: the only store is `on_faces`'s, of a `FaceRead`.
    let f: FaceRead = unsafe { core::mem::transmute(p) };
    f(path, off, cap)
}

#[cfg(feature = "selfdiag")]
fn face_forget(path: &str) {
    let p = FACE_FORGET.load(core::sync::atomic::Ordering::Acquire);
    if !p.is_null() {
        // SAFETY: the only store is `on_faces`'s, of a `fn(&str)`.
        let f: fn(&str) = unsafe { core::mem::transmute(p) };
        f(path);
    }
}

type ProbeRead = fn(&str, u64, usize) -> Option<Result<(Vec<u8>, i64), i64>>;
static PROBE_READ: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// Register the reader of a published in-memory probe leaf (idempotent; one atomic store). `None` from it = not its path.
#[allow(dead_code)] // no registrant on a build without a probe
pub fn on_probe(f: ProbeRead) {
    PROBE_READ.store(f as *mut (), core::sync::atomic::Ordering::Release);
}

fn probe_read(path: &str, off: u64, cap: usize) -> Option<Result<(Vec<u8>, i64), i64>> {
    let p = PROBE_READ.load(core::sync::atomic::Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    // SAFETY: the only store is `on_probe`'s, of a `ProbeRead`.
    let f: ProbeRead = unsafe { core::mem::transmute(p) };
    f(path, off, cap)
}

// HELDHOME (LEDGER SR10305) — a kernel tree held aside (`/.held-<tree>-<k>`, `/var/tmp/.held-linux-<k>`) is sealed like a
// set-aside home: a file in it with no owner row was judged by `/`'s row and read by every account.
// =====================================================================================================================

/// Rename the tree `d` to `to` and seal it, in one commit. Where the seal cannot be written (what is on the disk may be
/// damaged, which is why it is held) the plain rename still happens; the next boot's pass tries the seal again.
pub(super) fn hold_move(mt: &crate::fs::vfs::MountTable, d: &str, to: &str) -> Result<(), crate::fs::vfs::VfsError> {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        match crate::fs::unafs::relabel_move(d, Some(to), &sealed_row()) {
            Ok(()) => return Ok(()),
            Err(why) => serial_println!("[pathauth] tree {} held WITHOUT a seal reason={} (tried again at the next boot)", d, why),
        }
    }
    mt.rename(d, to, crate::fs::vfs::KERNEL_PRINCIPAL)
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn sealed_row() -> [(alloc::string::String, Option<::unafs::inode::AttributeValue>); 1] {
    [(alloc::string::String::from("owner"), Some(::unafs::inode::AttributeValue::String(alloc::string::String::from(pathauth_core::SEALED_OWNER))))]
}

/// Seal every held tree that has no seal yet, folder or file. One that cannot be sealed is said and tried again at the
/// next boot. (`/var/log/.held-<k>` is left as it is: each is one file under the row of the program that made it.)
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn seal_held_trees(mt: &crate::fs::vfs::MountTable) {
    use crate::fs::vfs::{AttrValue, KERNEL_PRINCIPAL as K};
    let (mut sealed, mut failed) = (0u32, 0u32);
    for (dir, base) in [("/", ""), ("/var/tmp", "/var/tmp")] {
        let Ok(ents) = mt.read_dir(dir) else {
            failed += 1;
            continue;
        };
        for e in ents.iter().filter(|e| e.name.starts_with(if base.is_empty() { ".held-" } else { ".held-linux-" })) {
            let p = alloc::format!("{}/{}", base, e.name);
            if matches!(mt.get_attr(&p, "owner", K), Ok(AttrValue::Str(s)) if s == pathauth_core::SEALED_OWNER) {
                continue;
            }
            match crate::fs::unafs::relabel_move(&p, None, &sealed_row()) {
                Ok(()) => sealed += 1,
                Err(_) => failed += 1,
            }
        }
    }
    if sealed + failed > 0 {
        serial_println!("[pathauth] held trees sealed={} failed={}", sealed, failed);
    }
}

// =====================================================================================================================
// QUARRYPRINCIPAL C2 (LEDGER SR10298) — the desktop and the shell act AS the person at the glass.
//
// `Actor` is one mount table, one principal and the session generation it was made in. `video/`, `shell.rs` and
// `drivers/hda_play.rs` reach files only through one (`unaos/scripts/glassauth-gate.sh` holds that), so a surface
// cannot forget whose access it is using. Three constructors: `person()` for every glass road, `for_line()` for a line
// of the shell (the kernel when the line came over the serial wire: the machine's console, a seat decision the owner
// may overrule), `kernel()` for the call sites the gate's allow-list names one by one.
// =====================================================================================================================

/// Why no handle was made: the login or lock screen is up, or nobody is logged in.
pub use pathauth_core::GlassWhy as Refused;

/// See the banner above. A handle is used by one task at a time.
pub struct Actor {
    /// Built at the first use ([`mt`](Actor::mt)): building one takes the block registry's lock, and a handle is copied under
    /// other locks (the player's job).
    pub(super) mt: core::cell::OnceCell<crate::fs::vfs::MountTable>,
    pub(super) who: alloc::string::String,
    /// The login generation a PERSON's handle was made in; `None` for the kernel's, which no logout ends.
    born: Option<u32>,
}

// SAFETY: `MountTable` is not `Send` only because it owns `Box<dyn VfsBackend>` and the trait has no `Send` bound; every
// backend is plain owned data (names, a block source) with no thread-bound state. A handle has one owner at a time: it
// is MOVED between tasks (into an export, a capture, a sound stream) and never shared, which is why it is not `Sync`.
unsafe impl Send for Actor {}

/// Is the login screen part of this build?
const SCREEN_BUILT: bool = cfg!(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")));

/// The login generation now (0 without `login`: it never moves).
pub fn session_gen() -> u32 {
    #[cfg(feature = "login")]
    return crate::fs::users::SESSION_GEN.load(core::sync::atomic::Ordering::Acquire);
    #[cfg(not(feature = "login"))]
    0
}

/// `[glassauth] refused reason=…`, once per reason per boot.
fn say_glass_refused(reason: &'static str, who: &str, path: &str) {
    static SAID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    let bit = match reason {
        "screen" => 1,
        "no-session" => 2,
        _ => 4,
    };
    if SAID.fetch_or(bit, core::sync::atomic::Ordering::AcqRel) & bit == 0 {
        serial_println!("[glassauth] refused reason={} who={} path={} (said once per boot)", reason, who, path);
    }
}

impl From<Refused> for VfsError {
    fn from(_: Refused) -> VfsError {
        VfsError::Denied
    }
}

/// The mount table it reaches files through, and the desktop's questions about a file (type, opener, facts, the Trash's
/// index), are in `fs/attrfacts.rs`: they ask app code, and this file names none (R142).
impl Actor {
    /// The person at the glass (`pathauth_core::glass_principal`). It never asks about the serial wire: a latch that a
    /// wire line set drains here as the person, or is refused under the screen.
    pub fn person() -> Result<Actor, Refused> {
        if fixture_now() {
            return Ok(Actor::kernel()); // a fixture's own body, on its own task ([`FixtureMark`])
        }
        if line_ended() {
            say_glass_refused(Refused::Ended.word(), "-", "-");
            return Err(Refused::Ended); // this task runs a line of a login that is over ([`LineMark`])
        }
        let born = session_gen(); // read first: a login or logout between this and the name ends the handle at its first use
        #[cfg(feature = "login")]
        let (up, session, root) = (screen_now(), session_principal(), crate::fs::users::root_session());
        #[cfg(not(feature = "login"))]
        let (up, session, root): (bool, Option<alloc::string::String>, bool) = (false, None, false);
        match pathauth_core::glass_principal(cfg!(feature = "login"), SCREEN_BUILT, up, session.as_deref(), root) {
            Ok(who) if who == crate::fs::vfs::KERNEL_PRINCIPAL => Ok(Actor::kernel()),
            Ok(who) => Ok(Actor { mt: core::cell::OnceCell::new(), who: alloc::string::String::from(who), born: Some(born) }),
            Err(why) => {
                say_glass_refused(why.word(), "-", "-");
                Err(why)
            }
        }
    }

    /// [`person`](Self::person), with the refusal as a clause a person reads.
    pub fn at_glass() -> Result<Actor, alloc::string::String> {
        Actor::person().map_err(|w| alloc::string::String::from(w.clause()))
    }

    /// Whoever typed the shell line now running: the kernel for a line of the serial wire, else the person.
    pub fn for_line() -> Result<Actor, Refused> {
        if wire_now() { Ok(Actor::kernel()) } else { Actor::person() }
    }

    /// The kernel. Every call site outside `fs/` is an entry of `unaos/scripts/glassauth-allow.txt` with its reason.
    pub fn kernel() -> Actor {
        Actor { mt: core::cell::OnceCell::new(), who: alloc::string::String::from(crate::fs::vfs::KERNEL_PRINCIPAL), born: None }
    }

    /// A handle every verb of which is refused: nobody may act now.
    pub fn refused() -> Actor {
        Actor { mt: core::cell::OnceCell::new(), who: alloc::string::String::from("anon"), born: Some(session_gen().wrapping_sub(1)) }
    }

    /// The desktop's own upkeep for the logged-in person (the Dock's Trash count): as that person, the lock screen up or
    /// not. Nobody logged in: refused.
    pub fn upkeep() -> Actor {
        if fixture_now() || wire_now() || !cfg!(feature = "login") {
            return Actor::kernel();
        }
        #[cfg(feature = "login")]
        if crate::fs::users::root_session() {
            return Actor::kernel();
        }
        let born = session_gen();
        match session_principal() {
            Some(who) => Actor { mt: core::cell::OnceCell::new(), who, born: Some(born) },
            None => Actor::refused(),
        }
    }

    /// The principal's spelling (`kernel`, `anon`, `user:<name>#<uid>`).
    pub fn who(&self) -> &str {
        &self.who
    }

    pub fn is_kernel(&self) -> bool {
        self.born.is_none()
    }

    /// The login generation of a person's handle (`None`: the kernel's, which logout leaves alone).
    pub fn session(&self) -> Option<u32> {
        self.born
    }

    /// A second handle of the same person and session, for a job on another task. It is as ended as this one.
    pub fn again(&self) -> Actor {
        Actor { mt: core::cell::OnceCell::new(), who: self.who.clone(), born: self.born }
    }

    /// Has this person's session ended?
    pub fn ended(&self) -> bool {
        self.born.is_some_and(|g| g != session_gen())
    }

    /// Asked first by every verb: a person's handle is refused once the session it was made in is over.
    pub(super) fn live(&self, path: &str) -> Result<(), VfsError> {
        if self.ended() {
            say_glass_refused("ended", &self.who, path);
            return Err(VfsError::Denied);
        }
        Ok(())
    }

    /// An absent name under a folder the person may not list answers as a refusal ([`hide_absent`]).
    pub(super) fn hide(&self, path: &str, e: VfsError) -> VfsError {
        let no = match e {
            VfsError::NoSuchPath => una_abi::ENOENT,
            VfsError::NotADirectory => una_abi::ENOTDIR,
            e => return e,
        };
        match hide_absent(self.mt(), path, &self.who, no) {
            una_abi::EACCES => VfsError::Denied,
            una_abi::EAGAIN => VfsError::Backend(crate::fs::vfs::BUSY), // a busy folder above: not known to be absent
            _ => e,
        }
    }

    // ── reads ──

    pub fn stat(&self, path: &str) -> Result<crate::fs::vfs::Stat, VfsError> {
        if self.is_kernel() {
            return self.mt().stat(path);
        }
        self.live(path)?;
        self.mt().open_read(path, &self.who).map_err(|e| self.hide(path, e))
    }

    pub fn read(&self, path: &str, off: u64, len: usize) -> Result<Vec<u8>, VfsError> {
        if self.is_kernel() {
            return self.mt().read(path, off, len);
        }
        self.live(path)?;
        crate::fs::vfs::vfs_busy("read", path, || self.mt().read_as(path, &self.who, off, len, u64::MAX)).map(|r| r.1).map_err(|e| self.hide(path, e))
    }

    /// The whole file, refused over `max` bytes (`MountTable::read_whole`; for a person the ask and the read are one resolution).
    pub fn read_whole(&self, path: &str, max: usize) -> Result<Vec<u8>, VfsError> {
        if self.is_kernel() {
            return self.mt().read_whole(path, max);
        }
        self.live(path)?;
        crate::fs::vfs::vfs_busy("read", path, || self.mt().read_as(path, &self.who, 0, max, max as u64)).map(|r| r.1).map_err(|e| self.hide(path, e))
    }

    /// The entries of a folder the principal may read, without the names it may not.
    pub fn read_dir(&self, path: &str) -> Result<Vec<crate::fs::vfs::DirEnt>, VfsError> {
        if self.is_kernel() {
            return self.mt().read_dir(path);
        }
        self.live(path)?;
        self.mt().list_as(path, &self.who).map_err(|e| self.hide(path, e))
    }

    pub fn get_attr(&self, path: &str, key: &str) -> Result<crate::fs::vfs::AttrValue, VfsError> {
        self.live(path)?;
        self.mt().get_attr(path, key, &self.who).map_err(|e| self.hide(path, e))
    }

    pub fn list_attrs(&self, path: &str) -> Result<Vec<(alloc::string::String, crate::fs::vfs::AttrValue)>, VfsError> {
        self.live(path)?;
        self.mt().list_attrs(path, &self.who).map_err(|e| self.hide(path, e))
    }

    pub fn query(&self, expr: &str) -> Result<Vec<(u64, alloc::string::String)>, VfsError> {
        self.live(expr)?;
        self.mt().query(expr, &self.who)
    }

    // ── writes ──

    /// The principal a change of `path` is made as. A FAT mount writes as the kernel only, so there the person's right is
    /// asked first (`MountTable::desk_write`: their own home on the system volumes, a medium bound to their session) and
    /// the write then goes out as the kernel; refused, or on any other volume, it is the person and the volume answers.
    pub(super) fn hand(&self, path: &str) -> &str {
        if !self.is_kernel() && self.mt().desk_write(path, &self.who) {
            return crate::fs::vfs::KERNEL_PRINCIPAL;
        }
        &self.who
    }

    pub fn create(&self, path: &str, kind: crate::fs::vfs::NodeKind) -> Result<crate::fs::vfs::Stat, VfsError> {
        self.live(path)?;
        self.mt().create(path, kind, self.hand(path))
    }

    pub fn write(&self, path: &str, off: u64, data: &[u8]) -> Result<usize, VfsError> {
        self.live(path)?;
        self.mt().write(path, off, data, self.hand(path))
    }

    pub fn write_all_at(&self, path: &str, off: u64, data: &[u8]) -> Result<usize, VfsError> {
        self.live(path)?;
        self.mt().write_all_at(path, off, data, self.hand(path))
    }

    pub fn put_file(&self, path: &str, data: &[u8]) -> Result<usize, VfsError> {
        self.live(path)?;
        self.mt().put_file(path, data, self.hand(path))
    }

    /// The principal of a step that changes two names: the kernel's hand needs a yes for both.
    fn hand_of(&self, a: &str, b: &str) -> &str {
        let (x, y) = (self.hand(a), self.hand(b));
        if x == y { x } else { &self.who }
    }

    /// Review R5 (SR10298): the swap also makes and removes `<path>.new`.
    fn swap_hand(&self, path: &str) -> &str {
        self.hand_of(path, &alloc::format!("{}.new", path))
    }

    pub fn put_file_atomic(&self, path: &str, data: &[u8]) -> Result<bool, VfsError> {
        self.live(path)?;
        self.mt().put_file_atomic(path, data, self.swap_hand(path))
    }

    /// UNAFSPERMIT (SR10262): a person's save (`MountTable::save_file`): in place where the volume keeps versions.
    pub fn save_file(&self, path: &str, data: &[u8]) -> Result<(), VfsError> {
        self.live(path)?;
        self.mt().save_file(path, data, self.swap_hand(path))
    }

    /// UNLINKRING-SAVE (SR10262): a whole file made again on request, no earlier version kept (`MountTable::put_store_atomic`).
    pub fn put_store_atomic(&self, path: &str, data: &[u8]) -> Result<bool, VfsError> {
        self.live(path)?;
        self.mt().put_store_atomic(path, data, self.swap_hand(path))
    }

    /// A file streamed beside the one it will replace ([`crate::fs::vfs::StreamOut`]); its bytes go to `tmp`.
    pub fn stream_begin(&self, path: &str) -> Result<crate::fs::vfs::StreamOut, VfsError> {
        self.live(path)?;
        crate::fs::vfs::StreamOut::begin(self.mt(), path, self.swap_hand(path))
    }

    pub fn stream_finish(&self, out: &crate::fs::vfs::StreamOut, keep: crate::fs::vfs::Keep) -> Result<(), VfsError> {
        self.live(&out.path)?;
        out.finish(self.mt(), self.swap_hand(&out.path), keep)
    }

    /// The partial is gone (`false`: it could not be removed, or the session is over).
    pub fn stream_abandon(&self, out: &crate::fs::vfs::StreamOut) -> bool {
        self.live(&out.path).is_ok() && out.abandon(self.mt(), self.swap_hand(&out.path))
    }

    pub fn truncate(&self, path: &str, size: u64) -> Result<(), VfsError> {
        self.live(path)?;
        self.mt().truncate(path, size, self.hand(path))
    }

    pub fn unlink(&self, path: &str) -> Result<(), VfsError> {
        self.live(path)?;
        self.mt().unlink(path, self.hand(path)).map_err(|e| self.hide(path, e))
    }

    pub fn remove_dir(&self, path: &str) -> Result<(), VfsError> {
        self.live(path)?;
        self.mt().remove_dir(path, self.hand(path)).map_err(|e| self.hide(path, e))
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<(), VfsError> {
        self.live(from)?;
        self.mt().rename(from, to, self.hand_of(from, to)).map_err(|e| self.hide(from, e))
    }

    /// UNLINKRING-SAVE (SR10262): a file onto a name that may hold one (`MountTable::rename_over`). `Unsupported`: the volume has
    /// no such step, nothing changed.
    pub fn rename_over(&self, from: &str, to: &str, keep: crate::fs::vfs::Keep) -> Result<(), VfsError> {
        self.live(from)?;
        let who = self.hand_of(from, to);
        self.mt().rename_over(from, to, who, who, keep).map_err(|e| self.hide(from, e))
    }

    pub fn set_attr(&self, path: &str, key: &str, v: crate::fs::vfs::AttrValue) -> Result<(), VfsError> {
        self.live(path)?;
        self.mt().set_attr(path, key, v, &self.who).map_err(|e| self.hide(path, e))
    }

    pub fn set_attrs(&self, path: &str, kv: &[(alloc::string::String, Option<crate::fs::vfs::AttrValue>)]) -> Result<(), VfsError> {
        self.live(path)?;
        self.mt().set_attrs(path, kv, &self.who).map_err(|e| self.hide(path, e))
    }

    pub fn remove_attr(&self, path: &str, key: &str) -> Result<(), VfsError> {
        self.live(path)?;
        self.mt().remove_attr(path, key, &self.who).map_err(|e| self.hide(path, e))
    }

    /// May the principal write `path` (an existing object: change it; an absent one: make it)?
    pub fn may_write(&self, path: &str) -> bool {
        if self.live(path).is_err() {
            return false;
        }
        let dir = self.mt().stat(path).is_ok_and(|s| s.kind == crate::fs::vfs::NodeKind::Dir);
        let at = if dir { alloc::format!("{}/-", path.trim_end_matches('/')) } else { alloc::string::String::from(path) };
        (!self.is_kernel() && self.mt().desk_write(&at, &self.who)) || may_write_at(self.mt(), path, &self.who, Intent::Object)
    }

    // ── versions: the volume is resolved once, the object found, asked and used in one hold ──

    /// `(seq, replaced-at, size)` of every kept version, newest first. `Unsupported`: the volume keeps none.
    pub fn versions(&self, path: &str) -> Result<Vec<(u64, u64, u64)>, VfsError> {
        self.live(path)?;
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        return crate::fs::unafs::versions_as(self.mt(), path, &self.who).map_err(|e| self.hide(path, e));
        #[allow(unreachable_code)]
        Err(VfsError::Unsupported)
    }

    /// How many earlier versions go with the file at `path` (0: none, or not this principal's to see).
    pub fn version_count(&self, path: &str) -> usize {
        self.versions(path).map_or(0, |v| v.len())
    }

    /// The whole contents of the version stamped `seq`.
    pub fn read_version(&self, path: &str, seq: u64) -> Result<Vec<u8>, VfsError> {
        self.live(path)?;
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        return crate::fs::unafs::read_version_as(self.mt(), path, &self.who, seq).map_err(|e| self.hide(path, e));
        #[allow(unreachable_code)]
        { let _ = seq; Err(VfsError::Unsupported) }
    }

    /// Make the version stamped `seq` the contents again: its replaced-at time.
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    pub fn restore_version(&self, path: &str, seq: u64) -> Result<u64, crate::fs::unafs::RestoreErr> {
        self.live(path)?;
        crate::fs::unafs::restore_version_as(self.mt(), path, &self.who, seq)
    }

    // ── the namespace (names of mounts, never contents) ──

    pub fn prefixes(&self) -> Vec<alloc::string::String> {
        self.mt().prefixes().iter().map(|p| alloc::string::String::from(*p)).collect()
    }

    pub fn volume_name(&self, path: &str) -> Result<alloc::string::String, VfsError> {
        self.mt().volume_name(path)
    }

    pub fn volume_id(&self, path: &str) -> Result<Option<u64>, VfsError> {
        self.mt().volume_id(path)
    }

    pub fn same_volume(&self, a: &str, b: &str) -> Result<bool, VfsError> {
        self.mt().same_volume(a, b)
    }

    pub fn write_veto(&self, path: &str) -> Result<Option<&'static str>, VfsError> {
        self.mt().write_veto(path)
    }

    /// The native volume's own spelling of `path`; `None` on any other volume. Names only.
    pub fn native_path(&self, path: &str) -> Option<alloc::string::String> {
        let (b, rel) = self.mt().resolve(path).ok()?;
        if b.volume_name() != "native" {
            return None;
        }
        let v = b.on_volume(rel);
        Some(if v.is_empty() { alloc::string::String::from("/") } else if v.starts_with('/') { v } else { alloc::format!("/{}", v) })
    }

    // ── words ──

    /// Why `e` refused `path`, as a clause a person reads.
    pub fn why(&self, path: &str, e: &VfsError) -> &'static str {
        if *e == VfsError::Denied && !self.is_kernel() && self.mt().doubt_at(path) {
            return pathauth_core::WHY_DOUBT;
        }
        Actor::words(e)
    }

    pub fn words(e: &VfsError) -> &'static str {
        match e {
            VfsError::Denied => pathauth_core::WHY_PERMISSION,
            VfsError::NoSuchPath | VfsError::NoSuchVolume => pathauth_core::WHY_ABSENT,
            VfsError::Unsupported => pathauth_core::WHY_VOLUME,
            VfsError::IsADirectory => pathauth_core::WHY_FOLDER,
            VfsError::NotADirectory => pathauth_core::WHY_NOT_FOLDER,
            VfsError::Backend(w) => pathauth_core::why_word(w).unwrap_or_else(|| pathauth_core::why_code(crate::fs::attrsys::errno_of(e))),
        }
    }
}

// ── the serial wire's line ──

/// The task running a line that came over the serial wire, or [`WIRE_NONE`].
static WIRE_TID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(pathauth_core::WIRE_NONE);

/// Is the current task running a line of the serial wire? An unknown task never is.
pub fn wire_now() -> bool {
    pathauth_core::is_wire(WIRE_TID.load(core::sync::atomic::Ordering::Acquire), crate::arch::sched::current_id())
}

/// Held around ONE dispatched line of the serial wire (`serialdoor.rs`, `shelltask.rs`), never around a task body: the
/// next line of the same job may be the person's. With the slot taken, or no task id, nothing is marked and the line
/// acts as the person.
pub struct WireMark(Option<u64>);

impl WireMark {
    pub fn enter() -> WireMark {
        use core::sync::atomic::Ordering::{AcqRel, Acquire};
        let id = crate::arch::sched::current_id().filter(|&t| t != 0 && t != pathauth_core::WIRE_NONE);
        WireMark(id.filter(|&t| WIRE_TID.compare_exchange(pathauth_core::WIRE_NONE, t, AcqRel, Acquire).is_ok()))
    }
}

impl Drop for WireMark {
    fn drop(&mut self) {
        if let Some(t) = self.0 {
            wire_clear(t);
        }
    }
}

/// Task `tid` is no longer running a wire line.
fn wire_clear(tid: u64) {
    use core::sync::atomic::Ordering::{AcqRel, Acquire};
    let _ = WIRE_TID.compare_exchange(tid, pathauth_core::WIRE_NONE, AcqRel, Acquire);
}

/// `tests glassauth`: put the mark at `v` for the `wire-untracked` leg; the old value is given back.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn glasswit_wire(v: u64) -> u64 {
    WIRE_TID.swap(v, core::sync::atomic::Ordering::AcqRel)
}

// ── the login a shell line was typed in ──

/// The tasks running a shell line now, and the login generation each line was typed in ([`ANY_SESSION`]: the serial
/// wire's). Only the task that owns a slot reads or writes its generation.
static LINE_TIDS: [core::sync::atomic::AtomicU64; 8] = [const { core::sync::atomic::AtomicU64::new(pathauth_core::WIRE_NONE) }; 8];
static LINE_GENS: [core::sync::atomic::AtomicU64; 8] = [const { core::sync::atomic::AtomicU64::new(ANY_SESSION) }; 8];
const ANY_SESSION: u64 = u64::MAX;

fn line_slot() -> Option<usize> {
    let t = crate::arch::sched::current_id()?;
    LINE_TIDS.iter().position(|s| s.load(core::sync::atomic::Ordering::Acquire) == t)
}

/// The login generation of the line this task runs; `None`: no line, or the serial wire's.
pub fn line_session() -> Option<u32> {
    let g = LINE_GENS[line_slot()?].load(core::sync::atomic::Ordering::Acquire);
    (g != ANY_SESSION).then_some(g as u32)
}

/// Is this task running a line whose login is over? Asked by [`Actor::person`], so by every right the line asks for.
pub fn line_ended() -> bool {
    !pathauth_core::line_live(line_session(), session_gen())
}

/// Review 844881e79, condition 1 (SR10298): held around ONE dispatched shell line, so a line that waited in the shell's
/// queue, or that is still running, never acts as the person who logs in after it was typed.
pub struct LineMark(Option<u64>);

impl LineMark {
    /// `typed`: the generation the line was typed in, `None` for the serial wire's. A line dispatched inside another keeps
    /// the outer one's mark. `Err`: every slot is taken, and the line is not to be run.
    pub fn enter(typed: Option<u32>) -> Result<LineMark, &'static str> {
        use core::sync::atomic::Ordering::{AcqRel, Acquire, Release};
        let Some(t) = crate::arch::sched::current_id().filter(|&t| t != 0 && t != pathauth_core::WIRE_NONE) else { return Ok(LineMark(None)) };
        if line_slot().is_some() {
            return Ok(LineMark(None));
        }
        let i = LINE_TIDS.iter().position(|s| s.compare_exchange(pathauth_core::WIRE_NONE, t, AcqRel, Acquire).is_ok()).ok_or("too many commands are running")?;
        LINE_GENS[i].store(typed.map_or(ANY_SESSION, u64::from), Release);
        Ok(LineMark(Some(t)))
    }
}

impl Drop for LineMark {
    fn drop(&mut self) {
        if let Some(t) = self.0 {
            line_clear(t);
        }
    }
}

fn line_clear(tid: u64) {
    use core::sync::atomic::Ordering::{AcqRel, Acquire};
    for s in &LINE_TIDS {
        let _ = s.compare_exchange(tid, pathauth_core::WIRE_NONE, AcqRel, Acquire);
    }
}

/// The scheduler reaped `tid`, a shell job that was aborted: the marks its guards would have dropped.
pub fn job_reaped(tid: u64) {
    wire_clear(tid);
    line_clear(tid);
}

/// Held around a fixture's body (`tests.rs`), whose right was asked when the line was read: it logs people in and out
/// itself, so its steps are not the typed line's.
pub struct LineLift(Option<(usize, u64)>);

impl LineLift {
    pub fn enter() -> LineLift {
        LineLift(line_slot().map(|i| (i, LINE_GENS[i].swap(ANY_SESSION, core::sync::atomic::Ordering::AcqRel))))
    }
}

impl Drop for LineLift {
    fn drop(&mut self) {
        if let Some((i, g)) = self.0 {
            LINE_GENS[i].store(g, core::sync::atomic::Ordering::Release);
        }
    }
}

// ── the machine's own fixtures ──

/// The tasks running a fixture body now (`tests.rs`), one slot each; `WIRE_NONE` = free.
static FIXTURE_TIDS: [core::sync::atomic::AtomicU64; 8] = [const { core::sync::atomic::AtomicU64::new(pathauth_core::WIRE_NONE) }; 8];

/// This task's id for [`FIXTURE_TIDS`]. The boot's own context has none; only a boot fixture of a test image runs there.
fn fixture_id() -> Option<u64> {
    match crate::arch::sched::current_id() {
        None if cfg!(feature = "tests-at-boot") => Some(pathauth_core::WIRE_NONE - 1),
        id => id.filter(|&t| t != 0 && t != pathauth_core::WIRE_NONE),
    }
}

pub fn fixture_now() -> bool {
    cfg!(feature = "witness") && fixture_id().is_some_and(|t| FIXTURE_TIDS.iter().any(|s| s.load(core::sync::atomic::Ordering::Acquire) == t))
}

/// Held around ONE fixture body: a fixture drives the glass's own functions, on files it made, with nobody at the glass.
/// Two takers in `tests.rs`: a boot fixture of a test image ([`boot`](Self::boot)), and `tests <name>`
/// ([`typed`](Self::typed)), where it is taken only for a wire line or with no user logged in: a logged-in person who
/// types `tests` runs the fixture as themself. A task
/// the fixture spawns is not marked, but for a bounded leg of it ([`leg`](Self::leg)). An image without `witness` never marks.
pub struct FixtureMark(Option<usize>);

impl FixtureMark {
    fn take() -> FixtureMark {
        use core::sync::atomic::Ordering::{AcqRel, Acquire};
        let Some(t) = fixture_id().filter(|_| cfg!(feature = "witness") && !fixture_now()) else { return FixtureMark(None) };
        FixtureMark(FIXTURE_TIDS.iter().position(|s| s.compare_exchange(pathauth_core::WIRE_NONE, t, AcqRel, Acquire).is_ok()))
    }

    #[cfg(feature = "tests-at-boot")]
    pub fn boot() -> FixtureMark {
        FixtureMark::take()
    }

    /// Is this task marked? Asked by a fixture that puts a leg on a task of its own (`renderwedge::run_bounded`).
    pub fn held() -> bool {
        fixture_now()
    }

    /// The leg's own mark, when the fixture that started it had one.
    pub fn leg(held: bool) -> FixtureMark {
        if held { FixtureMark::take() } else { FixtureMark(None) }
    }

    pub fn typed() -> FixtureMark {
        if wire_now() || session_principal().is_none() { FixtureMark::take() } else { FixtureMark(None) }
    }
}

impl Drop for FixtureMark {
    fn drop(&mut self) {
        if let Some(i) = self.0 {
            FIXTURE_TIDS[i].store(pathauth_core::WIRE_NONE, core::sync::atomic::Ordering::Release);
        }
    }
}

/// `tests glassauth` runs the glass's roads as real people: lift this task's fixture mark for its length.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn glasswit_lift() -> Option<usize> {
    let t = fixture_id()?;
    let i = FIXTURE_TIDS.iter().position(|s| s.load(core::sync::atomic::Ordering::Acquire) == t)?;
    FIXTURE_TIDS[i].store(pathauth_core::WIRE_NONE, core::sync::atomic::Ordering::Release);
    Some(i)
}

// ── what a logout ends, by registration (JOINHOOK's shape, SR10295): the kernel names no app ──

/// One step of a logout, in this order.
#[derive(Clone, Copy)]
pub enum Logout {
    /// Stop the jobs of login generation `.0`, waiting to uptime `.1` ms.
    Stop(u32, u64),
    /// The session still stands: save what is the person's.
    Save,
    /// The session is over: drop what it left waiting.
    Over,
}

/// What the person is told at their next login, if anything.
pub type OnLogout = fn(Logout) -> Option<&'static pathauth_core::Notice>;
/// The login generation whose logout has begun. A job whose module registers after the `Stop` step went round reads it here
/// ([`JobEnd::stops`]), so none starts unseen.
static CLOSING: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(NO_SESSION);
static ON_LOGOUT: [AtomicPtr<()>; 8] = [const { AtomicPtr::new(core::ptr::null_mut()) }; 8];

/// Register `f` (idempotent; atomics only). Asked for BEFORE the caller holds anything a logout must end.
pub fn on_logout(f: OnLogout) {
    use core::sync::atomic::Ordering::SeqCst;
    let p = f as *mut ();
    for s in &ON_LOGOUT {
        match s.compare_exchange(core::ptr::null_mut(), p, SeqCst, SeqCst) {
            Ok(_) => return,
            Err(q) if q == p => return,
            Err(_) => {}
        }
    }
    serial_println!("[users] logout hook REFUSED: every slot is taken");
}

/// Restart and Shut Down (`power::prelude`): the open session's work is saved, as at a Log Out.
pub fn save_before_power() {
    #[cfg(feature = "login")]
    logout_step(Logout::Save, &mut |_| ());
}

/// `users::logout`: every registered hook, one step.
#[cfg(feature = "login")]
pub(super) fn logout_step(step: Logout, told: &mut dyn FnMut(&'static pathauth_core::Notice)) {
    if let Logout::Stop(login, _) = step {
        CLOSING.store(login as u64, core::sync::atomic::Ordering::SeqCst);
    }
    for s in &ON_LOGOUT {
        let p = s.load(core::sync::atomic::Ordering::SeqCst);
        if !p.is_null() {
            // SAFETY: the only store is `on_logout`'s, of an `OnLogout`.
            let f: OnLogout = unsafe { core::mem::transmute(p) };
            if let Some(n) = f(step) {
                told(n);
            }
        }
    }
}

// ── sentences ──

/// `<before>"<leaf>"<after>: <why>.`, for a status line or the wire. A long name is shortened in its middle, so the reason
/// is on the line (review R8, SR10298).
pub fn says(s: &pathauth_core::Says, leaf: &str, why: &str) -> alloc::string::String {
    let (a, b, c) = pathauth_core::shorten(leaf, pathauth_core::STATUS_NAME);
    alloc::format!("{}\"{}{}{}\"{}: {}.", s.before, a, b, c, s.after, why)
}

/// [`says`] in a dialog's lines (64 characters): the clause on its own line.
pub fn says_dialog(s: &pathauth_core::Says, leaf: &str, why: &str) -> alloc::string::String {
    let short: alloc::string::String = leaf.chars().map(|c| if (' '..='~').contains(&c) { c } else { '?' }).collect();
    let (a, b, c) = pathauth_core::shorten(&short, s.room());
    let (x, y, z) = pathauth_core::shorten(why, pathauth_core::DIALOG_LINE - 1); // a reason that names a path may be long
    alloc::format!("{}\"{}{}{}\"{}:\n{}{}{}.", s.before, a, b, c, s.after, x, y, z)
}

// ── a logout ends the person's own jobs ──

/// What became of an ended job's unfinished file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    NoFile,
    Removed,
    Kept,
}

const NO_SESSION: u64 = u64::MAX;

/// QUARRYPRINCIPAL C6 (SR10298): one kind of long job (the export; the screenshot) and the logout that ends it. The mark
/// is the closing session's login generation, so it needs no clearing; the kernel's own job carries none and is left
/// running. Whoever gives the job up (the logout, or the task that has it on its stack) does so in [`give_up`](Self::give_up).
pub struct JobEnd {
    ending: core::sync::atomic::AtomicU64,
    /// The generation of the job a task holds ([`NO_SESSION`]: none, or the kernel's).
    holder: core::sync::atomic::AtomicU64,
    /// `(generation, what became of the file)`; `None` inside: its unlink is under way.
    out: crate::sync::Mutex<Option<(u32, Option<Ended>)>>,
}

impl JobEnd {
    pub const fn new() -> JobEnd {
        JobEnd { ending: core::sync::atomic::AtomicU64::new(NO_SESSION), holder: core::sync::atomic::AtomicU64::new(NO_SESSION), out: crate::sync::Mutex::new(None) }
    }

    /// Must `a`'s job stop: its session is closing, or over?
    pub fn stops(&self, a: &Actor) -> bool {
        a.ended() || a.session().is_some_and(|g| self.ending.load(core::sync::atomic::Ordering::Acquire) == g as u64 || CLOSING.load(core::sync::atomic::Ordering::SeqCst) == g as u64)
    }

    pub fn hold(&self, a: &Actor) {
        self.holder.store(a.session().map_or(NO_SESSION, |g| g as u64), core::sync::atomic::Ordering::Release);
    }

    pub fn free(&self) {
        self.holder.store(NO_SESSION, core::sync::atomic::Ordering::Release);
    }

    pub fn held(&self) -> bool {
        self.holder.load(core::sync::atomic::Ordering::Acquire) != NO_SESSION
    }

    pub fn held_by(&self, login: u32) -> bool {
        self.holder.load(core::sync::atomic::Ordering::Acquire) == login as u64
    }

    /// The logout of generation `login` begins.
    pub fn begin(&self, login: u32) {
        *self.out.lock() = None;
        self.ending.store(login as u64, core::sync::atomic::Ordering::Release);
    }

    /// Give `a`'s job up. `unlink` removes its unfinished file (`None`: it had made none) and says whether that worked; it
    /// is not called once the logout has already said the file is kept ([`late`](Self::late)).
    pub fn give_up(&self, a: &Actor, unlink: Option<&mut dyn FnMut() -> bool>) -> Ended {
        let told = a.session().filter(|_| self.stops(a));
        if let Some(g) = told {
            let mut o = self.out.lock();
            if let Some((h, Some(end))) = *o {
                if h == g {
                    return end;
                }
            }
            *o = Some((g, None));
        }
        let end = match unlink {
            None => Ended::NoFile,
            Some(f) => if f() { Ended::Removed } else { Ended::Kept },
        };
        if let Some(g) = told {
            *self.out.lock() = Some((g, Some(end)));
        }
        end
    }

    pub fn outcome(&self, login: u32) -> Option<Ended> {
        self.out.lock().filter(|o| o.0 == login).and_then(|o| o.1)
    }

    /// The logout's bound has passed: the outcome from here on is `Kept`, unless one was reached. `None`: the unlink is
    /// under way this instant; ask again.
    pub fn late(&self, login: u32) -> Option<Ended> {
        let mut o = self.out.lock();
        match *o {
            Some((g, end)) if g == login => end,
            _ => {
                *o = Some((login, Some(Ended::Kept)));
                Some(Ended::Kept)
            }
        }
    }
}

/// Is the login or lock screen up, for [`Actor::person`]?
#[cfg(feature = "login")]
fn screen_now() -> bool {
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    if GLASSWIT_DOWN.load(core::sync::atomic::Ordering::Acquire) {
        return false;
    }
    crate::fs::users::screen_up()
}

/// `tests glassauth`: a lane whose boot opened the login screen still runs the legs of a session at the desktop, after the
/// `screen` leg has run with it up.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub static GLASSWIT_DOWN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// NATIVEFILE: the file at `path` is about to change through an open handle: a copy of it the kernel keeps no longer stands for it.
pub fn changed(path: &str) {
    #[cfg(feature = "selfdiag")]
    face_forget(path);
    let _ = path;
}
