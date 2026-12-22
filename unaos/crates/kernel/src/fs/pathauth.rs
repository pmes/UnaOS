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
        let ents = mt.list_as(path, who).map_err(|e| hide_absent(mt, path, who, errno(e)))?;
        let out = crate::fs::vfs::listing_window(&ents, off, cap);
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
    if (e != una_abi::ENOENT && e != una_abi::ENOTDIR) || who == crate::fs::vfs::KERNEL_PRINCIPAL { // PATHAUTH3: a file mid-path is the same oracle
        return e;
    }
    let mut busy = false; // a busy ancestor is not an absent one: a farther, readable one must not answer for it
    let at = pathauth_core::nearest_existing(path, |p| match mt.stat(p) {
        Ok(_) => true,
        Err(e) => {
            busy = crate::fs::vfs::is_busy(&e);
            busy
        }
    });
    if busy {
        return una_abi::EAGAIN;
    }
    if mt.open_read(at, who).is_ok() { e } else { una_abi::EACCES }
}

/// PATHAUTH3 (SR10257): the root fixture names the boot FAT's write / create posture admits — the EL0 test fixtures'
/// names in a test image (`witness` + `tests-at-boot`), NONE in a shipped image: no test name decides posture there.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub const FAT_FIXTURES: &[&str] = &pathauth_core::FIXTURE_LEAVES;
#[cfg(not(all(feature = "witness", feature = "tests-at-boot")))]
pub const FAT_FIXTURES: &[&str] = &[];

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
            g.push(alloc::format!("The system folder {} could not be used and was set aside at {}.\nA fresh one was made.", _d, _to));
        }
        HELD_PENDING.store(true, core::sync::atomic::Ordering::Release);
        post_held_notes();
    }
}

/// Post every pending held-tree notice the glass takes; the rest wait for the next call.
fn post_held_notes() {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    if let Some(mut g) = HELD_NOTES.try_lock() {
        g.retain(|m| !notice(b"System folder set aside", m.as_bytes()));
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
    if *e == crate::fs::vfs::VfsError::Backend("unafs-mount") {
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
            return notice(b"Storage read-only", b"Files cannot be saved. The system's folders could not be checked at startup. Restart.");
        }
        return notice(b"Storage read-only", b"Files cannot be saved. The system's folders could not be secured at startup.\nRestart; if this repeats, the disk needs repair.");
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
pub fn session_principal() -> Option<alloc::string::String> {
    #[cfg(all(feature = "login", any(target_arch = "x86_64", feature = "aarch64_el0")))]
    {
        let mut b = [0u8; 32];
        let n = crate::arch::syscall::session_name(&mut b)?;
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
    return crate::arch::linuxabi::principal_ended(principal);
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

/// Listings and searches in flight (each asks every entry): a Doubt met there hides the entry and is not said.
static DOUBT_QUIET: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Held by a listing or search filter while it asks about its entries.
pub struct QuietDoubts;

impl QuietDoubts {
    pub fn hold() -> Self {
        DOUBT_QUIET.fetch_add(1, core::sync::atomic::Ordering::AcqRel);
        QuietDoubts
    }
}

impl Drop for QuietDoubts {
    fn drop(&mut self) {
        DOUBT_QUIET.fetch_sub(1, core::sync::atomic::Ordering::AcqRel);
    }
}

/// The last few objects a Doubt was said for (each said once per boot; a program retrying does not flood the glass).
static DOUBT_SAID: crate::sync::Mutex<[u64; 16]> = crate::sync::Mutex::new([0; 16]);

/// A non-kernel principal was refused object `id` because its row could not be decided: one serial line and one
/// notice on the glass, once per object per boot (the last 16 objects remembered).
pub fn say_doubt(id: u64, principal: &str) {
    if principal == crate::fs::vfs::KERNEL_PRINCIPAL || DOUBT_QUIET.load(core::sync::atomic::Ordering::Acquire) != 0 {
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
        notice(DOUBT.title.as_bytes(), DOUBT.text.as_bytes());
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

/// Register the notice poster (idempotent; one atomic store).
pub fn on_notice(f: Notice) {
    NOTICE.store(f as *mut (), core::sync::atomic::Ordering::Release);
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
fn hold_move(mt: &crate::fs::vfs::MountTable, d: &str, to: &str) -> Result<(), crate::fs::vfs::VfsError> {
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
