// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! HELDHOME (LEDGER SR10305) — the witness `tests heldhome`: home folders that were set aside, asked for through the
//! ring-3 path door as other people would, and given back by an administrator. One line per leg and one summary line,
//! `:: HELDHOME: legs=<n> refused=<n> -> PASS ::`. Compiled into test images only.

use crate::fs::vfs::{AttrValue, MountTable, NodeKind, KERNEL_PRINCIPAL as K};
use alloc::string::String;
use alloc::vec::Vec;

const STRANGER: &str = "user:hwx#4301";
const USER: &str = "heldwt";

/// Register `tests heldhome` once (`tests::ensure_shellux`).
pub fn ensure() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register_root("heldhome", selftest);
    }
}

struct Tally {
    legs: u32,
    refused: u32,
    failed: String,
}

impl Tally {
    /// One leg's verdict; `refused` = how many asks it saw refused.
    fn leg(&mut self, name: &str, ok: bool, refused: u32, said: &str) {
        serial_println!("[heldhome] {} {} -> {}", name, said, if ok { "ok" } else { "FAIL" });
        self.legs += 1;
        self.refused += refused;
        if !ok {
            if !self.failed.is_empty() {
                self.failed.push(',');
            }
            self.failed.push_str(name);
        }
    }
}

/// The ring-3 path door's body: does `who` get an answer for `path`?
fn served(nr: u64, path: &str, data: &[u8], who: &str) -> bool {
    let mut r = Vec::with_capacity(una_abi::PATH_IO_HDR_LEN + path.len() + data.len());
    r.extend_from_slice(&(path.len() as u16).to_le_bytes());
    r.extend_from_slice(&0u16.to_le_bytes());
    r.extend_from_slice(&0u32.to_le_bytes());
    r.extend_from_slice(&0u64.to_le_bytes());
    r.extend_from_slice(path.as_bytes());
    r.extend_from_slice(data);
    let cap = if nr == una_abi::SYS_PATH_READ { una_abi::PATH_IO_MAX } else { 0 };
    crate::fs::pathauth::fulfil(nr, &r, who, cap).is_ok()
}

fn reads(path: &str, who: &str) -> bool {
    served(una_abi::SYS_PATH_READ, path, &[], who)
}

fn writes(path: &str, who: &str) -> bool {
    served(una_abi::SYS_PATH_WRITE, path, b"x", who)
}

/// Remove the tree at `p` at kernel authority (the legs' own leftovers), a list instead of recursion.
fn sweep(mt: &MountTable, p: &str) {
    let mut dirs: Vec<String> = alloc::vec![String::from(p)];
    let mut i = 0;
    while i < dirs.len() && i < 256 {
        for e in mt.read_dir_kinds(&dirs[i]).unwrap_or_default() {
            if e.0 == "." || e.0 == ".." {
                continue;
            }
            let c = alloc::format!("{}/{}", dirs[i], e.0);
            if e.1 == NodeKind::Dir { dirs.push(c) } else { let _ = mt.unlink(&c, K); }
        }
        i += 1;
    }
    for d in dirs.iter().rev() {
        let _ = mt.remove_dir(d, K);
    }
}

pub fn selftest() {
    let mt = crate::shell::vfs_mount_table();
    let root = mt.volume_name("/").unwrap_or_else(|_| String::from("-"));
    if root == "-" {
        serial_println!(":: HELDHOME: root=- -> SKIP reason=no-root-bound ::");
        return;
    }
    let mut t = Tally { legs: 0, refused: 0, failed: String::new() };
    let _ = crate::fs::users::delete_user(USER.as_bytes());
    match crate::fs::users::create_user_unset(USER.as_bytes()) {
        Ok(uid) => {
            if root == "native" {
                #[cfg(feature = "unafs")]
                native_seal(&mt, &mut t, uid);
            }
            trash_deep(&mt, &mut t);
            if root != "native" {
                fat_record(&mut t, uid);
                fat_deluser(&mut t, uid);
            }
            let _ = crate::fs::users::delete_user(USER.as_bytes());
        }
        Err(e) => t.leg("user", false, 0, &alloc::format!("could not be made {:?}", e)),
    }
    if t.failed.is_empty() {
        serial_println!(":: HELDHOME: legs={} refused={} -> PASS :: root={} ::", t.legs, t.refused, root);
    } else {
        serial_println!(":: HELDHOME: legs={} refused={} failed=[{}] -> FAIL :: root={} ::", t.legs, t.refused, t.failed, root);
    }
}

/// Fault 1: a home with no owner row of its own (its files read by everyone) and a stranger's file inside is set aside
/// at the next `ensure_home`. Then nobody but the kernel reads or writes in it: not the public file, not the file whose
/// own row names the asker, not through a grant on the folder's top.
#[cfg(feature = "unafs")]
fn native_seal(mt: &MountTable, t: &mut Tally, uid: u32) {
    let home = alloc::format!("/home/{}", USER);
    sweep(mt, &home);
    let me = alloc::format!("user:{}#{}", USER, uid);
    let row = |p: &str, k: &str, v: &str| mt.set_attr(p, k, AttrValue::Str(String::from(v)), K).is_ok();
    let theirs = alloc::format!("{}/theirs.txt", home);
    let open = alloc::format!("{}/open.txt", home);
    let laid = mt.create(&home, NodeKind::Dir, K).is_ok()
        && mt.put_file(&open, b"open", K).is_ok()
        && mt.put_file(&theirs, b"theirs", K).is_ok()
        && row(&theirs, "owner", STRANGER)
        && row(&home, "grants:user:hwg#4302", "rw");
    let before = reads(&open, STRANGER) && reads(&theirs, STRANGER);
    let made = crate::fs::users::ensure_home(USER.as_bytes()).is_ok();
    let held = mt.read_dir("/home").unwrap_or_default().into_iter().map(|e| e.name).find(|n| n.starts_with(&alloc::format!(".held-{}-", USER)));
    let Some(held) = held else {
        t.leg("seal", false, 0, &alloc::format!("laid={} made={} held=none", laid, made));
        sweep(mt, &home);
        return;
    };
    let h = alloc::format!("/home/{}", held);
    let (hopen, htheirs) = (alloc::format!("{}/open.txt", h), alloc::format!("{}/theirs.txt", h));
    let mut got = 0u32;
    let mut no = 0u32;
    for who in ["anon", STRANGER, me.as_str(), "user:hwg#4302"] {
        for p in [&hopen, &htheirs] {
            for s in [reads(p, who), writes(p, who)] {
                if s { got += 1 } else { no += 1 }
            }
        }
    }
    let name = matches!(mt.get_attr(&h, crate::fs::heldhome::KEY_NAME, K), Ok(AttrValue::Str(s)) if s == USER);
    let id = matches!(mt.get_attr(&h, crate::fs::heldhome::KEY_UID, K), Ok(AttrValue::Int(n)) if n == uid as i64);
    let kept = mt.read(&hopen, 0, 16).is_ok_and(|b| b == b"open");
    t.leg("seal", laid && before && made && got == 0 && name && id && kept, no, &alloc::format!("before=open other_read={} served={} refused={} name_kept={} uid_kept={} files_kept={}", if got == 0 { "refused" } else { "SERVED" }, got, no, name, id, kept));
    sweep(mt, &h);
    sweep(mt, &home);
}

/// Fault 2: a FAT home that is set aside leaves a record of its name, uid and store, written before the rename; a home
/// from another users store with the same uid number does not keep the account from a fresh home.
fn fat_record(t: &mut Tally, uid: u32) {
    use crate::fs::{heldhome, users};
    let n = USER.as_bytes();
    let homed = users::ensure_home(n).is_ok();
    heldhome::cut_at(heldhome::CUT_PARK);
    let stopped = !users::pathwit_park(USER, uid);
    heldhome::cut_at(0);
    let first = users::heldwit_rec(uid) && users::pathwit_home_and_record(USER).0; // the record landed, the home had not moved
    let parked = users::pathwit_park(USER, uid);
    let rec = users::heldwit_parked(uid);
    let kept = rec.as_ref().is_some_and(|(_, name, ours)| name == USER && *ours);
    let own = users::ensure_home(n).is_err(); // this store's: no fresh home beside it
    let _ = users::pathwit_unpark(uid);
    let again = users::ensure_home(n).is_ok() && users::pathwit_homeuid_plant_store(USER, uid) && users::pathwit_park(USER, uid);
    let foreign = users::heldwit_parked(uid).is_some_and(|(_, _, ours)| !ours);
    let fresh = users::ensure_home(n);
    let _ = users::pathwit_unpark(uid);
    let ok = homed && stopped && first && parked && kept && own && again && foreign && fresh.is_ok();
    t.leg("record", ok, own as u32, &alloc::format!("record={} name_and_store_kept={} own_blocks={} foreign_store={} fresh={:?}", if stopped && first { "before-rename" } else { "NOT-FIRST" }, kept, own, foreign, fresh));
}

/// Fault 3: what is said about a deleted account's home is what happened to it.
fn fat_deluser(t: &mut Tally, uid: u32) {
    use crate::fs::users;
    let n = USER.as_bytes();
    let homed = users::ensure_home(n).is_ok();
    let gone = users::delete_user(n).is_ok();
    let words = users::deleted_home_words();
    let aside = users::heldwit_parked(uid).is_some() && !users::pathwit_home_and_record(USER).0;
    let _ = users::pathwit_unpark(uid);
    t.leg("deluser", homed && gone && aside && words == pathauth_core::HOME_WAS_SET_ASIDE, 0, &alloc::format!("set_aside={} said=\"{}\"", aside, words));
}

/// Fault 5: a folder 20 levels deep in a Trash is emptied, with everything in it. The folder is laid in the Trash itself
/// (a FAT moves no folder there yet).
fn trash_deep(mt: &MountTable, t: &mut Tally) {
    if crate::fs::pathauth::session_principal().is_some() {
        serial_println!("[heldhome] trash skip (a session is open: the Trash acts as that person)");
        return;
    }
    let made = crate::fs::users::ensure_home(USER.as_bytes()).is_ok();
    let home = alloc::format!("/home/{}", USER);
    let td = trash_core::trash_dir(&home);
    let mut ok = made && mt.create(&td, NodeKind::Dir, K).is_ok();
    let top = alloc::format!("{}/DEEP", td);
    let mut p = top.clone();
    for _ in 0..20 {
        ok = ok && mt.create(&p, NodeKind::Dir, K).is_ok() && mt.put_file(&alloc::format!("{}/F.TXT", p), b"x", K).is_ok();
        p.push_str("/D");
    }
    let r = trash_core::empty(&mut crate::fs::trash::Mt(crate::shell::vfs_mount_table()), &home);
    let gone = mt.stat(&top).is_err();
    t.leg("trash", ok && r == Ok(1) && gone, 0, &alloc::format!("depth=20 laid={} emptied={:?} gone={}", ok, r, gone));
    sweep(mt, &td);
}
