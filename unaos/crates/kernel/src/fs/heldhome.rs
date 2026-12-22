// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! HELDHOME (LEDGER SR10305) — home folders that were set aside: how they are closed, what is remembered about them, and
//! how an administrator gives them back.
//!
//! On a native root a set-aside home is `/home/.held-<name>-<k>`. [`set_aside`] makes it one: in ONE commit the folder's
//! owner row becomes `pathauth_core::SEALED_OWNER` (which governs everything below it, `unafs::effective_row`), its
//! `grants:` rows go, the `una:held-*` attributes record whose it was, and it takes its new name. On a FAT a set-aside
//! home is `HOME/<uid 8 hex>.<NNN>`; `pathauth_core::set_aside_fat` refuses it for every principal before any row is read.

#[cfg(feature = "unafs")]
use crate::fs::vfs::{AttrValue, MountTable, NodeKind, VfsError, KERNEL_PRINCIPAL as K};
#[cfg(feature = "unafs")]
use ::unafs::inode::AttributeValue;
#[cfg(feature = "unafs")]
use alloc::string::String;

/// What a native set-aside home's top folder remembers. Shown to an administrator, never trusted.
#[cfg(feature = "unafs")]
pub const KEY_NAME: &str = "una:held-name";
/// The owner row the seal replaced (`none` for a folder without one).
#[cfg(feature = "unafs")]
pub const KEY_ROW: &str = "una:held-row";
#[cfg(feature = "unafs")]
pub const KEY_UID: &str = "una:held-uid";
#[cfg(feature = "unafs")]
pub const KEY_STORE: &str = "una:held-store";
#[cfg(feature = "unafs")]
pub const KEY_TIME: &str = "una:held-time";

/// Set the home at `from` aside as `to` (`None`: it already lies aside, close it where it is). `was` = the folder's own
/// owner row; `uid` = the account it belonged to. All of it lands in one commit or none does.
#[cfg(feature = "unafs")]
pub fn set_aside(from: &str, to: Option<&str>, name: &str, was: Option<&str>, uid: u32) -> Result<(), &'static str> {
    let text = |s: &str| Some(AttributeValue::String(String::from(s)));
    let kv = [
        (String::from("owner"), text(pathauth_core::SEALED_OWNER)),
        (String::from(KEY_NAME), text(name)),
        (String::from(KEY_ROW), text(was.unwrap_or("none"))),
        (String::from(KEY_UID), Some(AttributeValue::Int(uid as i64))),
        (String::from(KEY_STORE), Some(AttributeValue::Int(crate::fs::users::store_id_now() as i64))),
        (String::from(KEY_TIME), Some(AttributeValue::Int(crate::clock::unix_now().unwrap_or(0) as i64))),
    ];
    crate::fs::unafs::relabel_move(from, to, &kv)
}

/// The boot's own step (`pathauth::stamp_trees`): close every home an earlier kernel set aside without a seal. A folder
/// that cannot be closed is said on the wire and tried again at the next boot.
#[cfg(feature = "unafs")]
pub fn seal_older(mt: &MountTable) {
    let Ok(ents) = mt.read_dir("/home") else {
        serial_println!("[heldhome] older homes NOT looked at reason=home-listing");
        return;
    };
    let (mut sealed, mut failed) = (0u32, 0u32);
    for e in ents.iter().filter(|e| e.name.starts_with(".held-")) {
        let p = alloc::format!("/home/{}", e.name);
        if !matches!(mt.stat(&p), Ok(s) if s.kind == NodeKind::Dir) {
            continue;
        }
        let was = match mt.get_attr(&p, "owner", K) {
            Ok(AttrValue::Str(s)) if s == pathauth_core::SEALED_OWNER => continue,
            Ok(AttrValue::Str(s)) => Some(s),
            Ok(_) | Err(VfsError::Backend("no-attr")) => None,
            Err(_) => {
                failed += 1;
                continue;
            }
        };
        // `.held-<name>-<k>`; the uid is the old row's, when it names one
        let rest = &e.name[6..];
        let name = rest.rsplit_once('-').map_or(rest, |(n, _)| n);
        let uid = was.as_deref().and_then(|r| r.rsplit_once('#')).and_then(|(_, u)| u.parse().ok()).unwrap_or(0);
        match set_aside(&p, None, name, was.as_deref(), uid) {
            Ok(()) => sealed += 1,
            Err(_) => failed += 1,
        }
    }
    if sealed + failed > 0 {
        serial_println!("[heldhome] older homes sealed={} failed={}", sealed, failed);
    }
}

/// A planned stop at a named point, for the witness's power-cut legs: `true` once after [`cut_at`] armed it. Always
/// `false` in a shipped image.
pub fn cut(_point: u32) -> bool {
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    return CUT.compare_exchange(_point, 0, core::sync::atomic::Ordering::AcqRel, core::sync::atomic::Ordering::Relaxed).is_ok();
    #[cfg(not(all(feature = "witness", feature = "tests-at-boot")))]
    false
}

#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
static CUT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Arm [`cut`] at `point` (0 = disarm).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn cut_at(point: u32) {
    CUT.store(point, core::sync::atomic::Ordering::Release);
}

/// FAT: the record of a home being set aside is written, its rename is not.
pub const CUT_PARK: u32 = 1;
