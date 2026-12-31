//! CHARTER: Kernel — fs-core
//!
//! BOOTFATSEAM (rmbp-ledger B453, SECREVIEW F3, R99): the kernel's own stores — the users table (`USERS.DAT`) and
//! the holocron store (`BTBOND.DAT`) — live on the UnaFS root as KERNEL-OWNED leaves of `/system` once the boot FAT
//! is sacred (an x86 native root, [`crate::fs::bootfat::sacred`]). One mount table (`shell::vfs_mount_table`), one
//! ACL: every leaf written here is stamped `owner=kernel`, so the native evaluators (`unafs::read_authz`,
//! `vfs::native_write_authz`) refuse every other principal; a leaf that does NOT carry `owner=kernel` is not adopted
//! (a program may have planted it in the still-public `/system` before the migration — ROOTACL B456 owns the
//! directory's own ACL).
//!
//! Publish discipline (the FAT stores' own): stage the temp, read it back, drop the live leaf, rename the temp over
//! it. A failure before the rename leaves the previous generation live.

use alloc::string::String;
use alloc::vec::Vec;

/// The directory every kernel-owned leaf lives in.
pub const DIR: &str = "/system";

/// `/system/<leaf>`.
pub fn path(leaf: &str) -> String {
    alloc::format!("{}/{}", DIR, leaf)
}

/// Are the kernel's stores on UnaFS this boot? (The boot FAT is sacred = an x86 native root is bound.)
pub fn active() -> bool {
    crate::fs::bootfat::sacred()
}

/// BUSYKERNEL (SR10235): `Some(owned)` from the inode, `None` when the inode could not be READ — an unreadable owner
/// row is a read error, never "not kernel-owned" (that verdict replaced the leaf with the FAT copy).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn owner_is_kernel(id: u64) -> Option<bool> {
    use ::unafs::inode::AttributeValue;
    crate::fs::unafs::with_unafs_read(|fs| match fs.read_inode(id) {
        Ok(ino) => Some(matches!(ino.attributes.get("owner"), Some(AttributeValue::String(s)) if s == crate::fs::vfs::KERNEL_PRINCIPAL)),
        Err(_) => None,
    })
    .unwrap_or(None)
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn stamp_kernel(id: u64) -> bool {
    use ::unafs::inode::AttributeValue;
    crate::fs::unafs::with_unafs_write(|fs| {
        fs.set_attribute(id, String::from("owner"), AttributeValue::String(String::from(crate::fs::vfs::KERNEL_PRINCIPAL))).is_ok()
    })
    .unwrap_or(false)
}

#[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
fn owner_is_kernel(_id: u64) -> Option<bool> {
    Some(false)
}

#[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
fn stamp_kernel(_id: u64) -> bool {
    false
}

/// What a read of a kernel-owned leaf found.
pub enum Leaf {
    /// The bytes of a leaf that carries `owner=kernel`.
    Kernel(Vec<u8>),
    /// No such leaf.
    Absent,
    /// A leaf at that name WITHOUT `owner=kernel` — refused, never adopted.
    Foreign,
    /// The volume answered with an error (or a leaf larger than `max`).
    Error(&'static str),
}

/// Read `/system/<leaf>` (bounded by `max`) at kernel authority, adopted only when it is kernel-owned.
pub fn read(leaf: &str, max: usize) -> Leaf {
    use crate::fs::vfs::NodeKind;
    let mt = crate::shell::vfs_mount_table();
    let p = path(leaf);
    let st = match mt.stat(&p) {
        Ok(s) => s,
        Err(e) if stat_absent(&e) => return Leaf::Absent,
        Err(e) => return Leaf::Error(read_word(&e)), // BUSYKERNEL (SR10235): an unreadable stat is an error, never "absent"
    };
    if st.kind != NodeKind::File {
        return Leaf::Foreign;
    }
    match st.id.map(owner_is_kernel) {
        Some(Some(true)) => {}
        Some(None) => return Leaf::Error("owner"),
        _ => return Leaf::Foreign,
    }
    match mt.read_whole(&p, max) {
        Ok(b) => Leaf::Kernel(b),
        Err(crate::fs::vfs::VfsError::Backend("too-big")) => Leaf::Error("oversize"),
        Err(e) => Leaf::Error(read_word(&e)),
    }
}

/// BUSYKERNEL (SR10235): the ONE classifier of a stat error for a kernel store — only `NoSuchPath` is absence.
pub fn stat_absent(e: &crate::fs::vfs::VfsError) -> bool {
    matches!(e, crate::fs::vfs::VfsError::NoSuchPath)
}

/// The wire word for a read error: `busy` for the retryable refusal, else `read`.
fn read_word(e: &crate::fs::vfs::VfsError) -> &'static str {
    if crate::fs::vfs::is_busy(e) { "busy" } else if *e == crate::fs::vfs::VfsError::Backend("unafs-damaged") { "damaged" } else { "read" } // READSIDEFIX (SR10249, F4)
}

/// Remove `/system/<leaf>` at kernel authority. Absent is success.
pub fn unlink(leaf: &str) -> Result<(), &'static str> {
    let mt = crate::shell::vfs_mount_table();
    let p = path(leaf);
    match mt.stat(&p) {
        Ok(_) => {}
        Err(e) if stat_absent(&e) => return Ok(()),
        Err(_) => return Err("stat"), // BUSYKERNEL (SR10235): unreadable is not absent
    }
    mt.unlink(&p, crate::fs::vfs::KERNEL_PRINCIPAL).map_err(|_| "unlink")
}

/// Whole-leaf rewrite of `/system/<leaf>` (the primitive; [`publish`] is the swap). Creates `/system` when absent.
pub fn write(leaf: &str, data: &[u8]) -> Result<(), &'static str> {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL};
    let mt = crate::shell::vfs_mount_table();
    if mt.stat(DIR).is_err() {
        mt.create(DIR, NodeKind::Dir, KERNEL_PRINCIPAL).map_err(|_| "mkdir-system")?;
    }
    let p = path(leaf);
    if mt.stat(&p).is_ok() {
        mt.unlink(&p, KERNEL_PRINCIPAL).map_err(|_| "unlink-old")?;
    }
    let st = mt.create(&p, NodeKind::File, KERNEL_PRINCIPAL).map_err(|_| "create")?;
    // Owned BEFORE a byte lands: there is no window in which the leaf is public and holds data.
    if !st.id.map(stamp_kernel).unwrap_or(false) {
        let _ = mt.unlink(&p, KERNEL_PRINCIPAL);
        return Err("owner-stamp");
    }
    let n = mt.write(&p, 0, data, KERNEL_PRINCIPAL).map_err(|_| "write")?;
    if n != data.len() {
        return Err("short-write");
    }
    Ok(())
}

/// Publish `data` as `/system/<live>` in ONE transaction (ONESAVE, LEDGER SR11149): the old leaf, and a `/system/<tmp>` that an
/// interrupted save of an earlier version left, go, and the new one comes with its owner and its bytes, read back before the commit.
/// A refusal or a power cut at any point leaves the old leaf, whole; there is no moment without one, and no half leaf.
///
/// NO HISTORY, ON PURPOSE (LEDGER SR10262): these leaves are the accounts (`USERS.DAT`, password hashes) and the Bluetooth
/// bonds (`BTBOND.DAT`, link keys) on a UnaFS root, and a replaced hash or key must not stay readable as an earlier version.
/// They keep none only because the live leaf is UNLINKED here, in the same transaction, before the new one is made. Never move this to
/// a call that keeps versions (`MountTable::save_file`, `put_file_atomic`, `rename_over` with `Keep::Person`).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn publish(live: &str, tmp: &str, data: &[u8]) -> Result<(), &'static str> {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL};
    use ::unafs::inode::AttributeValue;
    let mt = crate::shell::vfs_mount_table();
    match mt.stat(DIR) {
        Ok(_) => {}
        Err(e) if stat_absent(&e) => mt.create(DIR, NodeKind::Dir, KERNEL_PRINCIPAL).map(|_| ()).map_err(|_| "mkdir-system")?,
        Err(_) => return Err("stat"),
    }
    let mut rows = alloc::collections::BTreeMap::new();
    rows.insert(String::from("owner"), AttributeValue::String(String::from(KERNEL_PRINCIPAL)));
    let r = crate::fs::unafs::with_unafs_write(|fs| {
        fs.set_autocommit(false);
        let r = one_save(fs, live, tmp, &rows, data);
        if r.is_err() && !fs.ram_clean() {
            crate::fs::unafs::request_mount_discard();
        }
        fs.set_autocommit(true);
        r
    });
    crate::fs::ns_bump(r.unwrap_or(Err("busy")))
}

/// The steps of [`publish`], with autocommit off, and their one commit.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn one_save(
    fs: &mut crate::fs::unafs::KernelUnaFS,
    live: &str,
    tmp: &str,
    rows: &alloc::collections::BTreeMap<String, ::unafs::inode::AttributeValue>,
    data: &[u8],
) -> Result<(), &'static str> {
    use ::unafs::Replaced;
    let dir = fs.resolve_path(DIR).map_err(|_| "system")?;
    for name in [tmp, live] {
        match fs.unlink(dir, name) {
            Ok(_) => {}
            Err(e) if crate::fs::unafs::is_absent(&e) => {}
            Err(_) => return Err("unlink"),
        }
    }
    let id = match fs.replace_fresh(dir, live, rows, data) {
        Replaced::Staged(id) => id,
        _ => return Err("write"),
    };
    match fs.read_data(id, 0, data.len() as u64) {
        Ok(b) if b[..] == data[..] => {}
        _ => return Err("readback"),
    }
    fs.commit().map_err(|_| "commit")
}

#[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
pub fn publish(_live: &str, _tmp: &str, _data: &[u8]) -> Result<(), &'static str> {
    Err("no-unafs")
}

/// Rename `/system/<from>` to `/system/<to>`, replacing `to` (the quarantine move).
pub fn rename(from: &str, to: &str) -> Result<(), &'static str> {
    let mt = crate::shell::vfs_mount_table();
    unlink(to)?;
    mt.rename(&path(from), &path(to), crate::fs::vfs::KERNEL_PRINCIPAL).map_err(|_| "rename")
}
