// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! HELDHOME (LEDGER SR10305) — the witness `tests heldhome`: home folders that were set aside, asked for through the
//! ring-3 path door as other people would, and given back by an administrator. One line per leg and one summary line,
//! `:: HELDHOME: legs=<n> refused=<n> -> PASS ::`. Compiled into test images only.

/// r44 (LEDGER SR10711): the legs over the login screen, and the session a desktop fixture needs.
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "loginst", feature = "witness", feature = "tests-at-boot"))]
mod latewit;

use crate::fs::vfs::{AttrValue, MountTable, NodeKind, KERNEL_PRINCIPAL as K};
use alloc::string::String;
use alloc::vec::Vec;

const STRANGER: &str = "user:hwx#4301";
const USER: &str = "heldwt";
/// The witness's administrator, the account whose home is set aside, the account made from a kept folder.
const ADM: &str = "heldad";
const OLD: &str = "heldol";
const NEW: &str = "heldnw";

/// Register `tests heldhome` once (`tests::ensure_shellux`).
pub fn ensure() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "loginst"))]
        latewit::ensure();
        crate::tests::register_root("heldhome", selftest);
        crate::fs::notrun::register();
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

pub(super) fn reads(path: &str, who: &str) -> bool {
    served(una_abi::SYS_PATH_READ, path, &[], who)
}

pub(super) fn writes(path: &str, who: &str) -> bool {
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

/// The Trash's I/O as whoever is logged in now; nobody: refused.
fn the_trash() -> crate::fs::trash::Mt {
    use crate::fs::pathauth::Actor;
    crate::fs::trash::Mt(Actor::person().unwrap_or_else(|_| Actor::refused()))
}

pub fn selftest() {
    let mt = crate::shell::vfs_mount_table();
    let root = mt.volume_name("/").unwrap_or_else(|_| String::from("-"));
    if root == "-" {
        serial_println!(":: HELDHOME: root=- -> SKIP reason=no-root-bound ::");
        return;
    }
    // `pathwit` logs people in and out; the two must not overlap (native lane n4: another boot task ran it meanwhile)
    let t0 = crate::arch::ms();
    while !crate::fs::pathwit::OVER.load(core::sync::atomic::Ordering::Acquire) {
        if crate::arch::ms().saturating_sub(t0) > 420_000 { // it may itself wait 180 s for the disk turn
            serial_println!(":: HELDHOME: root={} -> SKIP reason=pathauth-witness-still-running ::", root);
            return;
        }
        #[cfg(target_arch = "x86_64")]
        crate::arch::sched::sleep_ms(200);
        #[cfg(not(target_arch = "x86_64"))]
        crate::arch::sched::yield_now();
    }
    let _turn = crate::tests::disk_turn("heldhome"); // F36 (SR10477): its accounts are in the root `replace` spoils; after the wait, never around it
    if crate::fs::users::user_count() == 0 || crate::fs::pathauth::session_principal().is_some() {
        serial_println!(":: HELDHOME: root={} -> SKIP reason=empty-users-store-or-open-session (a test account is never the first user) ::", root);
        return;
    }
    // F20 (SR10446): this test deletes the accounts it makes; one a person made under such a name is never touched
    if let Some(n) = [USER, ADM, OLD, NEW].iter().find(|n| crate::fs::users::id_of(n.as_bytes()).is_some() || mt.stat(&home_path(&mt, n)).is_ok()) {
        serial_println!(":: HELDHOME: root={} -> SKIP reason=name-in-use name={} (an account or a home of that name is on this machine) ::", root, n);
        return;
    }
    let _ = crate::fs::pathauth::glasswit_lift(); // the Trash legs act as real people, never as a fixture ([`the_trash`])
    crate::fs::pathauth::GLASSWIT_DOWN.store(crate::fs::users::screen_up(), core::sync::atomic::Ordering::Release);
    let mut t = Tally { legs: 0, refused: 0, failed: String::new() };
    match crate::fs::users::create_user_unset(USER.as_bytes()) {
        Ok(uid) => {
            if root == "native" {
                #[cfg(feature = "unafs")]
                {
                    native_seal(&mt, &mut t, uid);
                    native_trees(&mt, &mut t);
                    native_deluser(&mt, &mut t);
                }
            }
            trash_gone(&mt, &mut t);
            if root != "native" {
                fat_record(&mut t, uid);
            }
            match admin_open(&mut t) {
                Some(pw) => {
                    trash_deep(&mt, &mut t);
                    if root == "native" {
                        #[cfg(feature = "unafs")]
                        native_restore(&mt, &mut t, uid, &pw);
                    } else {
                        fat_restore(&mt, &mut t, uid, &pw);
                    }
                    ui(&mut t);
                    let _ = crate::fs::users::logout();
                    let _ = crate::fs::users::delete_user(ADM.as_bytes());
                }
                None => t.leg("list", false, 0, "the witness's administrator could not log in"),
            }
            if root != "native" {
                fat_deluser(&mut t, uid);
            }
            for n in [USER, ADM, OLD, NEW] {
                if let Some(u) = crate::fs::users::id_of(n.as_bytes()) {
                    let _ = crate::fs::users::delete_user(n.as_bytes());
                    let _ = crate::fs::users::pathwit_unpark(u);
                }
                sweep(&mt, &alloc::format!("/home/{}", n));
            }
        }
        Err(e) => t.leg("user", false, 0, &alloc::format!("could not be made {:?}", e)),
    }
    crate::fs::pathauth::GLASSWIT_DOWN.store(false, core::sync::atomic::Ordering::Release);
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
    let made = crate::fs::users::ensure_home(ADM.as_bytes()).is_ok(); // the person logged in: the Trash acts as they
    let home = home_path(mt, ADM);
    let td = trash_core::trash_dir(&home);
    let mut ok = made && mt.create(&td, NodeKind::Dir, K).is_ok();
    let top = alloc::format!("{}/DEEP", td);
    let mut p = top.clone();
    for _ in 0..20 {
        ok = ok && mt.create(&p, NodeKind::Dir, K).is_ok() && mt.put_file(&alloc::format!("{}/F.TXT", p), b"x", K).is_ok();
        p.push_str("/D");
    }
    let r = trash_core::empty(&mut the_trash(), &home);
    let gone = mt.stat(&top).is_err();
    t.leg("trash", ok && r == Ok(1) && gone, 0, &alloc::format!("depth=20 laid={} emptied={:?} gone={}", ok, r, gone));
    sweep(mt, &td);
}

/// Review 8: with nobody logged in, the Trash does nothing (it acted as the kernel).
fn trash_gone(mt: &MountTable, t: &mut Tally) {
    let made = crate::fs::users::ensure_home(USER.as_bytes()).is_ok();
    let home = home_path(mt, USER);
    let td = trash_core::trash_dir(&home);
    let f = alloc::format!("{}/LEFT.TXT", td);
    let laid = made && !users::root_session() && mt.create(&td, NodeKind::Dir, K).is_ok() && mt.put_file(&f, b"x", K).is_ok();
    let r = trash_core::empty(&mut the_trash(), &home);
    let there = mt.stat(&f).is_ok();
    t.leg("trash-gone", laid && r.is_err() && there, 1, &alloc::format!("laid={} session=none emptied={:?} file={}", laid, r, if there { "stays" } else { "GONE" }));
    sweep(mt, &td);
}

/// Review 4: a kernel tree an earlier kernel held aside with no seal is read by everyone until the boot's pass.
#[cfg(feature = "unafs")]
fn native_trees(mt: &MountTable, t: &mut Tally) {
    let d = &trash_core::join("/", &alloc::format!(".held-{}-0", USER));
    let f = alloc::format!("{}/open.txt", d);
    let laid = mt.create(d, NodeKind::Dir, K).is_ok() && mt.remove_attr(d, "owner", K).map_or(true, |_| true) && mt.put_file(&f, b"open", K).is_ok();
    let before = reads(&f, STRANGER);
    crate::fs::pathauth::seal_held_trees(mt);
    let (got, no) = opened(&[f], &["anon", STRANGER]);
    t.leg("trees", laid && before && got == 0, no, &alloc::format!("laid={} before={} other_read={}", laid, if before { "open" } else { "closed" }, if got == 0 { "refused" } else { "SERVED" }));
    sweep(mt, d);
}

/// Review 6: a home with no owner row is closed when its account is deleted, not when somebody gives it back.
#[cfg(feature = "unafs")]
fn native_deluser(mt: &MountTable, t: &mut Tally) {
    let made = users::create_user_unset(OLD.as_bytes()).is_ok() && users::ensure_home(OLD.as_bytes()).is_ok();
    let home = alloc::format!("/home/{}", OLD);
    let laid = made && mt.remove_attr(&home, "owner", K).is_ok() && mt.put_file(&alloc::format!("{}/open.txt", home), b"open", K).is_ok();
    let before = reads(&alloc::format!("{}/open.txt", home), STRANGER);
    let gone = users::delete_user(OLD.as_bytes()).is_ok();
    let words = users::deleted_home_words();
    let held = mt.read_dir("/home").unwrap_or_default().into_iter().map(|e| e.name).find(|n| n.starts_with(&alloc::format!(".held-{}-", OLD)));
    let at = held.as_ref().map_or(home.clone(), |h| alloc::format!("/home/{}", h));
    let f = alloc::format!("{}/open.txt", at);
    let kept = mt.stat(&f).is_ok();
    let (got, no) = opened(&[f], &["anon", STRANGER]);
    let ok = laid && before && gone && held.is_some() && kept && got == 0 && words == pathauth_core::HOME_WAS_SET_ASIDE;
    t.leg("deluser-open", ok, no, &alloc::format!("before={} after={} files_kept={} said=\"{}\"", if before { "open" } else { "closed" }, if got == 0 { "refused" } else { "SERVED" }, kept, words));
    sweep(mt, &at);
}

/// Review 2: a search that walks (every FAT root; a native one until its index is ready) shows the person logged in
/// their own files and nothing of the kept folder `leaf` or of another person's home.
fn search_leg(mt: &MountTable, t: &mut Tally) {
    let own = home_path(mt, ADM);
    let base = String::from(own.rsplit_once('/').map_or("/", |x| x.0));
    let mine = alloc::format!("{}/HWOWN.TXT", own);
    let theirs = alloc::format!("{}/HWOWN2.TXT", home_path(mt, USER));
    let laid = mt.put_file(&mine, b"m", K).is_ok() && users::ensure_home(USER.as_bytes()).is_ok() && mt.put_file(&theirs, b"t", K).is_ok();
    let kept = kept_named(OLD).map(|k| alloc::format!("{}/{}", base, k.leaf));
    let who = crate::fs::search::asker();
    let count = |v: &[String]| {
        let own = v.iter().any(|p| p.eq_ignore_ascii_case(&mine));
        (own, v.iter().filter(|p| kept.as_ref().is_some_and(|k| p.starts_with(k.as_str())) || p.eq_ignore_ascii_case(&theirs)).count())
    };
    let roots = [base.clone()];
    let mut w = crate::fs::search::Walk::new(&roots, crate::fs::search::SNAP_BUDGET, &who, false);
    let mut walk: Vec<String> = Vec::new();
    while !w.done() {
        walk.extend(w.step().into_iter().map(|h| h.path));
    }
    let (own1, bad1) = count(&walk);
    #[cfg(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let quarry = Some(count(&crate::video::quarry::live::toolbar::heldwit_walk(&base, "TXT", &who)));
    #[cfg(not(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    let quarry: Option<(bool, usize)> = None;
    let t0 = crate::arch::ms();
    let whole = crate::fs::search::snapshot(crate::fs::search::SNAP_BUDGET);
    let ms = crate::arch::ms().saturating_sub(t0);
    let t0 = crate::arch::ms();
    let all = crate::fs::search::snapshot_from(&[String::from("/")], crate::fs::search::SNAP_BUDGET, K).hits.len(); // no question asked: what the walk alone costs
    let kms = crate::arch::ms().saturating_sub(t0);
    let ok = laid && kept.is_some() && own1 && bad1 == 0 && quarry.map_or(true, |q| q.0 && q.1 == 0);
    let word = |q: (bool, usize)| alloc::format!("own={} others={}", if q.0 { "shown" } else { "MISSING" }, q.1);
    t.leg("search", ok, 0, &alloc::format!("laid={} kept={} launcher=[{}] quarry=[{}] step_ms={} whole_names={} whole_ms={} unasked_names={} unasked_ms={}", laid, kept.is_some(), word((own1, bad1)), quarry.map_or(String::from("not in this build"), word), w.slowest, whole.hits.len(), ms, all, kms));
    let _ = mt.unlink(&mine, K);
    let _ = mt.unlink(&theirs, K);
}

/// Review 3: the last write of New Account fails: no account is left, the folder is still kept with its settings folder
/// where it was, and its own sentence is said. The caller asks the same thing again.
fn new_fail(mt: &MountTable, t: &mut Tally, new: impl Fn() -> Result<String, KeptNo>) {
    hh::cut_at(hh::CUT_FINAL);
    let r = new();
    hh::cut_at(0);
    let none = users::id_of(NEW.as_bytes()).is_none();
    let base = String::from(home_path(mt, ADM).rsplit_once('/').map_or("/", |x| x.0));
    let k = kept_named(OLD);
    let native = users::home_is_native_now();
    let settings = k.as_ref().is_some_and(|k| native || mt.stat(&alloc::format!("{}/{}/settings/LOGIN.TXT", base, k.leaf)).is_ok());
    t.leg("new-fail", r == Err(KeptNo::Undone) && none && k.is_some() && settings, 0, &alloc::format!("account={} folder={} settings={} said=\"{}\"", if none { "none" } else { "LEFT" }, if k.is_some() { "kept" } else { "LOST" }, if settings { "in-place" } else { "MOVED" }, r.map_or_else(|e| String::from(e.words()), |s| s)));
}

/// The record: a folder taken by the administrator themselves is in it, and only the kernel reads its file.
fn log_leg(mt: &MountTable, t: &mut Tally) {
    let own = home_path(mt, ADM);
    let laid = lay_old(mt).is_some();
    let r = kept_named(OLD).map(|k| kept_apply(&k.leaf, Choice::Give(String::from(ADM)))).unwrap_or(Err(KeptNo::Gone));
    let text = hh::record_read().unwrap_or_default();
    let has = |s: &str| text.lines().any(|l| l.ends_with(s));
    let own_line = has("heldad took the files of heldol for their own account.");
    let others = has("heldad gave the files of heldol to heldwt.") && has("The entry above did not finish.") && has("The entry above is not finished yet.");
    // a FAT folder move cut at each step: the record says how each one ended
    let ends = users::home_is_native_now() || (text.contains("The files for heldwt were moved: finished ") && text.contains("The files for heldwt were not moved: undone "));
    let file = if users::home_is_native_now() { String::from("/system/HOMES.LOG") } else { alloc::format!("{}/HCRON/HELDHOME/HOMES.LOG", own.rsplit_once("/HOME/").map_or("", |x| x.0)) };
    let there = mt.stat(&file).is_ok();
    let me = crate::fs::search::asker();
    let (got, no) = opened(&[file], &["anon", STRANGER, &me]);
    t.leg("log", laid && r.is_ok() && own_line && others && ends && there && got == 0, no, &alloc::format!("own={} others={} ends={} file={} read_by_others={}", if own_line { "written" } else { "MISSING" }, if others { "written" } else { "MISSING" }, if ends { "written" } else { "MISSING" }, if there { "there" } else { "MISSING" }, got));
    for d in ["Files from heldol", "EARLIER.001"] {
        sweep(mt, &alloc::format!("{}/{}", own, d));
    }
}

// ---- giving a kept home back -------------------------------------------------------------------------------------------

use crate::fs::heldhome::{self as hh, Choice, Kept};
use crate::fs::users;
use pathauth_core::{Back, KeptNo};

fn kept_apply(leaf: &str, choice: Choice) -> Result<String, KeptNo> {
    crate::shell::homes::kept_apply(leaf, &choice)
}

/// [`kept_apply`] on the `kept-homes` task, as Settings and the shell run it, with the task's stack high mark (F16, SR10445).
fn by_worker(t: &mut Tally, choice: Choice) -> Result<String, KeptNo> {
    static ANSWER: crate::sync::Mutex<Option<(Result<String, KeptNo>, Option<usize>)>> = crate::sync::Mutex::new(None);
    let Some(k) = kept_named(OLD) else { return Err(KeptNo::Gone) };
    *ANSWER.lock() = None;
    let job: hh::Job = alloc::boxed::Box::new(move || {
        let r = kept_apply(&k.leaf, choice);
        #[cfg(target_arch = "x86_64")]
        let high = crate::arch::sched::current_stack_high().map(|h| h.1);
        #[cfg(not(target_arch = "x86_64"))]
        let high = crate::arch::without_interrupts(crate::arch::sched::current_stack_high);
        *ANSWER.lock() = Some((r, high));
    });
    let on = match hh::post(job) {
        Ok(()) => "kept-homes",
        Err(job) => {
            job();
            "this-task"
        }
    };
    let t0 = crate::arch::ms();
    let got = loop {
        if let Some(a) = ANSWER.lock().take() {
            break Some(a);
        }
        if crate::arch::ms().saturating_sub(t0) > 60_000 {
            break None;
        }
        #[cfg(target_arch = "x86_64")]
        crate::arch::sched::sleep_ms(5);
        #[cfg(not(target_arch = "x86_64"))]
        crate::arch::sched::yield_now();
    };
    let high = got.as_ref().and_then(|a| a.1).unwrap_or(0);
    t.leg("worker", got.as_ref().is_some_and(|a| a.0.is_ok()), 0, &alloc::format!("task={} answered={} stack_high={}", on, got.is_some(), high));
    got.map_or(Err(KeptNo::Busy), |a| a.0)
}

/// F9 and F10 (SR10444): `homes new` as it is typed. No character of the password comes back to the shell's line
/// (`prompt_key` answers 0 for a key that is the shell's) or into its history, and a Log Out ends the question and the prompt.
fn prompt_leg(t: &mut Tally, pw: &[u8]) {
    const TYPED: &[u8] = b"held-typed-pw";
    let mut con = crate::console::Console::new();
    let n = hh::list().ok().and_then(|l| l.iter().position(|k| k.name == OLD)).map_or(String::new(), |i| alloc::format!("{}", i + 1));
    let ask = |con: &mut crate::console::Console| users::shell_verb("homes", &["new", &n, NEW], con);
    ask(&mut con);
    let yes = b"yes\r".iter().all(|&c| users::prompt_key(c, &mut con) != 0);
    let prompted = users::prompt_live();
    let to_line = TYPED.iter().filter(|&&c| users::prompt_key(c, &mut con) == 0).count();
    let still = users::prompt_live();
    let word = core::str::from_utf8(TYPED).unwrap_or("?");
    let in_history = crate::shell::history_lines().iter().any(|l| l.contains(word));
    let _ = users::prompt_key(b'\r', &mut con);
    let _ = users::prompt_key(b'x', &mut con);
    // Log Out with the prompt up, then with the question up
    let _ = users::logout();
    let gone = !users::prompt_live() && users::prompt_key(b'y', &mut con) == 0;
    let mut back = users::login(ADM.as_bytes(), pw).is_ok();
    ask(&mut con);
    let asked = users::prompt_key(b'y', &mut con) == 1;
    let _ = users::logout();
    let over = users::prompt_key(b'e', &mut con) == 0;
    back &= users::login(ADM.as_bytes(), pw).is_ok();
    let none = users::id_of(NEW.as_bytes()).is_none() && kept_named(OLD).is_some();
    let ok = yes && prompted && still && to_line == 0 && !in_history && gone && asked && over && back && none;
    t.leg("prompt", ok, 0, &alloc::format!("asked={} prompted={} typed={} to_shell_line={} in_history={} logout_ends_prompt={} logout_ends_question={} logged_in_again={} nothing_changed={}", yes && asked, prompted && still, TYPED.len(), to_line, in_history, gone, over, back, none));
}

/// Where `name`'s home is asked for by path: `/home/<name>` on a native root; on a FAT, `HOME/<name>` on the volume that
/// holds the accounts (the FAT lane has it on its card, not on the boot volume).
fn home_path(mt: &MountTable, name: &str) -> String {
    if !users::home_is_native_now() {
        for p in mt.prefixes() {
            let p = if p == "/" { "" } else { p };
            if mt.stat(&alloc::format!("{}/HCRON/HOMEUID/{}", p, name.to_ascii_uppercase())).is_ok() {
                return alloc::format!("{}/HOME/{}", p, name);
            }
        }
    }
    alloc::format!("/home/{}", name)
}

/// Step 3: who gets the list. Nobody without a session, not a standard account, an administrator. Leaves the
/// administrator logged in and returns its password (16 random bytes, hex, never printed).
fn admin_open(t: &mut Tally) -> Option<Vec<u8>> {
    let mut raw = [0u8; 16];
    if crate::rand::getrandom(&mut raw) != raw.len() {
        return None;
    }
    let pw: Vec<u8> = raw.iter().flat_map(|b| alloc::format!("{:02x}", b).into_bytes()).collect();
    let no = |r: Result<Vec<Kept>, KeptNo>| matches!(r, Err(KeptNo::NotAdmin));
    let none = no(hh::list()) && kept_apply("x", Choice::Trash) == Err(KeptNo::NotAdmin);
    // a third account: one that has logged out gets no home by name until its next login (`principal_ended`), and USER's
    // reads are asked for below
    let id = users::create_user(OLD.as_bytes(), &pw).ok();
    let plain = id.is_some() && users::login(OLD.as_bytes(), &pw).is_ok() && no(hh::list()) && kept_apply("x", Choice::Trash) == Err(KeptNo::NotAdmin);
    let _ = users::logout();
    let _ = users::delete_user(OLD.as_bytes());
    sweep(&crate::shell::vfs_mount_table(), &home_path(&crate::shell::vfs_mount_table(), OLD));
    if let Some(u) = id {
        let _ = users::pathwit_unpark(u);
    }
    let made = users::create_user(ADM.as_bytes(), &pw).is_ok() && users::set_role(ADM.as_bytes(), users::Role::Admin).is_ok();
    let open = made && users::login(ADM.as_bytes(), &pw).is_ok();
    let n = hh::list();
    let ok = none && plain && open && n.is_ok();
    t.leg("list", ok, 4 * (none && plain) as u32, &alloc::format!("admin={} plain={} none={}", n.map_or(String::from("REFUSED"), |v| alloc::format!("{}", v.len())), if plain { "refused" } else { "SERVED" }, if none { "refused" } else { "SERVED" }));
    open.then_some(pw)
}

fn kept_named(name: &str) -> Option<Kept> {
    hh::list().ok()?.into_iter().find(|k| k.name == name)
}

/// How many of `who` get an answer for reading or writing any of `paths`.
fn opened(paths: &[String], who: &[&str]) -> (u32, u32) {
    let (mut got, mut no) = (0, 0);
    for p in paths {
        for w in who {
            for s in [reads(p, w), writes(p, w)] {
                if s { got += 1 } else { no += 1 }
            }
        }
    }
    (got, no)
}

/// A deleted account's home with files in it: a plain one, one that is a stranger's by its own row (native), a folder of
/// 20 files, and a settings folder. `Some(uid)` of the account that is gone.
fn lay_old(mt: &MountTable) -> Option<u32> {
    let uid = users::create_user_unset(OLD.as_bytes()).ok()?;
    let mut ok = users::ensure_home(OLD.as_bytes()).is_ok();
    let h = home_path(mt, OLD);
    ok = ok && mt.put_file(&alloc::format!("{}/A.TXT", h), b"a", K).is_ok() && mt.put_file(&alloc::format!("{}/THEIRS.TXT", h), b"t", K).is_ok();
    for d in ["SUB", "settings"] {
        ok = ok && mt.create(&alloc::format!("{}/{}", h, d), NodeKind::Dir, K).is_ok();
    }
    ok = ok && mt.put_file(&trash_core::join(&alloc::format!("{}/{}", h, "settings"), "LOGIN.TXT"), b"run", K).is_ok();
    for i in 0..20 {
        ok = ok && mt.put_file(&alloc::format!("{}/SUB/F{:02}.TXT", h, i), b"f", K).is_ok();
    }
    if users::home_is_native_now() {
        let row = |p: String, k: &str, v: &str| mt.set_attr(&p, k, AttrValue::Str(String::from(v)), K).is_ok();
        ok = ok && row(alloc::format!("{}/THEIRS.TXT", h), "owner", STRANGER) && row(h.clone(), "grants:user:hwg#4302", "rw") && row(alloc::format!("{}/SUB", h), "grants:user:hwg#4302", "rw");
    }
    let gone = users::delete_user(OLD.as_bytes()).is_ok();
    if !(ok && gone) {
        serial_println!("[heldhome] lay ok={} deleted={}", ok, gone);
    }
    (ok && gone).then_some(uid)
}

fn files_in(top: &str) -> Vec<String> {
    ["A.TXT", "THEIRS.TXT", "SUB/F00.TXT", "SUB/F19.TXT"].iter().map(|f| alloc::format!("{}/{}", top, f)).collect()
}

#[cfg(feature = "unafs")]
fn native_restore(mt: &MountTable, t: &mut Tally, uid: u32, pw: &[u8]) {
    use crate::fs::unafs::{batch_write, with_unafs_read};
    sweep(mt, &alloc::format!("/home/{}", OLD));
    let me = alloc::format!("user:{}#{}", USER, uid);
    let everyone = ["anon", STRANGER, "user:hwg#4302", me.as_str()];
    let held = || kept_named(OLD).map(|k| (k.leaf.clone(), alloc::format!("/home/{}", k.leaf)));
    let give = || kept_named(OLD).map(|k| kept_apply(&k.leaf, Choice::Give(String::from(USER)))).unwrap_or(Err(KeptNo::Gone));
    let laid = lay_old(mt).is_some();
    // step 4: an entry whose object says it is another folder's, or has another name, refuses the whole folder
    let f = alloc::format!("/home/{}/SUB/F07.TXT", OLD);
    let ids = with_unafs_read(|fs| Some((fs.resolve_path(&f).ok()?, fs.resolve_path(&alloc::format!("/home/{}/SUB", OLD)).ok()?, fs.resolve_path("/home").ok()?))).ok().flatten();
    let relink = |id: u64, dir: u64, name: &str| batch_write(|fs| fs.relink(id, dir, name)).is_some_and(|r| r.is_ok());
    let (mut parent, mut name, mut mended) = (false, false, false);
    if let Some((id, sub, other)) = ids {
        parent = relink(id, other, "F07.TXT") && give() == Err(KeptNo::Damaged);
        name = relink(id, sub, "OTHER.TXT") && give() == Err(KeptNo::Damaged);
        mended = relink(id, sub, "F07.TXT");
    }
    let (got, no) = match held() {
        Some((_, h)) => opened(&files_in(&h), &everyone),
        None => { // a refusal that did not come: the folder was given away; the next leg gets a new one
            sweep(mt, &alloc::format!("/home/{}/Files from {}", USER, OLD));
            let _ = lay_old(mt);
            (1, 0)
        }
    };
    t.leg("check", laid && parent && name && mended && got == 0, no + 2, &alloc::format!("wrong_parent={} wrong_name={} left_closed={}", if parent { "refused" } else { "TAKEN" }, if name { "refused" } else { "TAKEN" }, got == 0));
    search_leg(mt, t);
    // step 5: stopped in the strip, stopped before the last commit: closed to everyone. Then done: the receiver's only
    let (mut closed, mut refused) = (true, 0);
    for c in [hh::CUT_STRIP, hh::CUT_FINAL] {
        hh::cut_at(c);
        let r = give();
        hh::cut_at(0);
        let at = held().map(|x| x.1).unwrap_or_default();
        let (got, no) = opened(&files_in(&at), &everyone);
        refused += no;
        closed &= r == Err(KeptNo::Unfinished) && got == 0 && mt.stat(&at).is_ok();
    }
    let said = give();
    let top = alloc::format!("/home/{}/Files from {}", USER, OLD);
    let files = files_in(&top);
    let mine = files.iter().filter(|p| reads(p, &me) && writes(p, &me)).count();
    let adm = users::id_of(ADM.as_bytes()).map(|u| alloc::format!("user:{}#{}", ADM, u)).unwrap_or_default();
    let (got, no) = opened(&files, &["anon", STRANGER, "user:hwg#4302", &adm]);
    let bare = matches!(mt.get_attr(&top, hh::KEY_NAME, K), Err(_));
    let owner = matches!(mt.get_attr(&top, "owner", K), Ok(AttrValue::Str(s)) if s == me);
    let ok = closed && said.is_ok() && mine == files.len() && got == 0 && bare && owner && held().is_none();
    t.leg("ufs-give", ok, refused + no, &alloc::format!("cut_each_step={} after={} receiver={}/{} said=\"{}\"", if closed { "closed" } else { "OPEN" }, if got == 0 { "receiver-only" } else { "OTHERS-TOO" }, mine, files.len(), said.unwrap_or_else(|e| String::from(e.words()))));
    users::given_say(uid);
    sweep(mt, &top);
    // step 8
    let was = lay_old(mt);
    let _ = mt.create(&alloc::format!("/home/{}", NEW), NodeKind::Dir, K);
    let new = || kept_named(OLD).map(|k| kept_apply(&k.leaf, Choice::New(String::from(NEW), Some(pw.to_vec())))).unwrap_or(Err(KeptNo::Gone));
    let taken = new() == Err(KeptNo::NameTaken) && users::id_of(NEW.as_bytes()).is_none();
    sweep(mt, &alloc::format!("/home/{}", NEW));
    prompt_leg(t, pw);
    new_fail(mt, t, new);
    let made = by_worker(t, Choice::New(String::from(NEW), Some(pw.to_vec())));
    new_leg(mt, t, was, taken, made);
    // step 9
    let laid = lay_old(mt).is_some();
    let r = kept_named(OLD).map(|k| kept_apply(&k.leaf, Choice::Trash)).unwrap_or(Err(KeptNo::Gone));
    trash_leg(mt, t, laid, r);
    log_leg(mt, t);
}

fn new_leg(mt: &MountTable, t: &mut Tally, was: Option<u32>, taken: bool, made: Result<String, KeptNo>) {
    let id = users::id_of(NEW.as_bytes());
    let fresh = id.is_some() && id != was;
    let standard = users::role_of(NEW.as_bytes()) == Some(users::Role::Standard);
    let h = home_path(mt, NEW);
    let me = alloc::format!("user:{}#{}", NEW, id.unwrap_or(0));
    let files = files_in(&h);
    let mine = files.iter().filter(|p| reads(p, &me)).count();
    let (got, no) = opened(&files, &["anon", STRANGER]);
    let aside = mt.stat(&alloc::format!("{}/settings", h)).is_err() && mt.stat(&alloc::format!("{}/settings.old/LOGIN.TXT", h)).is_ok();
    let ok = was.is_some() && taken && made.is_ok() && fresh && standard && aside && mine == files.len() && got == 0;
    t.leg("new", ok, no + taken as u32, &alloc::format!("uid={} role={} login_items={} name_taken={} files={}/{} others={} made={:?}", if fresh { "fresh" } else { "OLD-OR-NONE" }, if standard { "standard" } else { "OTHER" }, if aside { "aside" } else { "LEFT" }, if taken { "refused" } else { "TAKEN" }, mine, files.len(), got, made));
    let _ = users::delete_user(NEW.as_bytes());
    if let Some(u) = id {
        for k in hh::list().unwrap_or_default().into_iter().filter(|k| k.name == NEW || k.uid == u) {
            let p = alloc::format!("{}/{}", h.rsplit_once('/').map_or("", |x| x.0), k.leaf);
            sweep(mt, &p);
        }
    }
    sweep(mt, &h);
}

fn trash_leg(mt: &MountTable, t: &mut Tally, laid: bool, r: Result<String, KeptNo>) {
    let home = home_path(mt, ADM);
    let mut tm = the_trash();
    let there = mt.read_dir(&trash_core::trash_dir(&home)).unwrap_or_default().iter().any(|e| e.name.starts_with("Files from") || e.name.eq_ignore_ascii_case("EARLIER.001"));
    let emptied = trash_core::empty(&mut tm, &home);
    let ok = laid && r.is_ok() && there && matches!(emptied, Ok(n) if n >= 1) && kept_named(OLD).is_none();
    t.leg("trash-kept", ok, 0, &alloc::format!("laid={} moved={:?} in_admins_trash={} emptied={:?}", laid, r, there, emptied));
}

fn fat_restore(mt: &MountTable, t: &mut Tally, uid: u32, pw: &[u8]) {
    let me = alloc::format!("user:{}#{}", USER, uid);
    let Ok(fs) = users::store_volume() else { return t.leg("fat-back", false, 0, "store volume") };
    // step 6: Put Back, for a home with a record and for one from before there were records
    let made = users::ensure_home(USER.as_bytes()).is_ok();
    let h = home_path(mt, USER);
    let f = alloc::format!("{}/MINE.TXT", h);
    let laid = made && mt.put_file(&f, b"mine", K).is_ok() && users::pathwit_park(USER, uid);
    let kept = || hh::list().ok().and_then(|l| l.into_iter().find(|k| k.uid == uid));
    let back = || kept().map(|k| kept_apply(&k.leaf, Choice::Back)).unwrap_or(Err(KeptNo::Gone));
    let offered = kept().is_some_and(|k| k.offers.back == Back::Yes);
    hh::cut_at(hh::CUT_BACK);
    let stopped = back() == Err(KeptNo::Unfinished);
    hh::cut_at(0);
    let (stands, rec) = users::pathwit_home_and_record(USER);
    let parked = stopped && !stands && rec && kept().is_some();
    let r = back();
    let home = r.is_ok() && users::ensure_home(USER.as_bytes()).is_ok() && reads(&f, &me) && !reads(&f, STRANGER) && kept().is_none();
    let again = users::pathwit_park(USER, uid);
    if let Some(k) = kept() {
        users::held_rec_drop(&fs, &k.leaf);
    }
    let unchecked = again && kept().is_some_and(|k| k.offers.back == Back::Unchecked) && back().is_ok() && reads(&f, &me);
    let ok = laid && offered && parked && home && unchecked;
    t.leg("fat-back", ok, 1, &alloc::format!("rec=first cut={} home_back={} recordless={}", if parked { "parked" } else { "LOST" }, home, if unchecked { "put-back" } else { "STUCK" }));
    let _ = mt.unlink(&f, K);

    // step 4 on a FAT: a folder that contains itself, two names on one chain
    let homes = users::fat_home_dir(&fs).unwrap_or(0);
    let top_of = |k: &Kept| fs.locate_in_dir(homes, &k.leaf).map(|e| e.0.first_cluster()).unwrap_or(0);
    let give = || kept_named(OLD).map(|k| kept_apply(&k.leaf, Choice::Give(String::from(USER)))).unwrap_or(Err(KeptNo::Gone));
    let mut laid = lay_old(mt).is_some();
    let (mut looped, mut twice) = (false, false);
    if let Some(top) = kept_named(OLD).map(|k| top_of(&k)).filter(|&c| c >= 2) {
        if let (Ok((sub, l, o)), Ok((a, _, _)), Ok((b, bl, bo))) = (fs.locate_in_dir(top, "SUB"), fs.locate_in_dir(top, "A.TXT"), fs.locate_in_dir(top, "THEIRS.TXT")) {
            looped = fs.heldwit_entry(l, o, top, 0) && give() == Err(KeptNo::Damaged);
            laid &= fs.heldwit_entry(l, o, sub.first_cluster(), 0);
            twice = fs.heldwit_entry(bl, bo, a.first_cluster(), b.size) && give() == Err(KeptNo::Damaged);
            laid &= fs.heldwit_entry(bl, bo, b.first_cluster(), b.size);
        }
    }
    t.leg("check", laid && looped && twice, 2, &alloc::format!("loop={} twice={}", if looped { "refused" } else { "TAKEN" }, if twice { "refused" } else { "TAKEN" }));

    search_leg(mt, t);
    // step 7: a folder move cut after each of its writes, then the recovery the next start runs
    let mine_fc = fs.locate_in_dir(homes, USER).map(|e| e.0.first_cluster()).unwrap_or(0);
    let (mut each, mut dots, mut kept_all) = (String::new(), true, true);
    for c in 1..=4 {
        if kept_named(OLD).is_none() {
            laid &= lay_old(mt).is_some();
        }
        let Some(k) = kept_named(OLD) else { laid = false; break };
        let top = top_of(&k);
        hh::cut_at(hh::CUT_MOVE + c);
        let stopped = give() == Err(KeptNo::Unfinished);
        hh::cut_at(0);
        let mended = hh::move_recover(&fs);
        let old = fs.locate_in_dir(homes, &k.leaf).is_ok_and(|e| e.0.first_cluster() == top);
        let new = fs.locate_in_dir(mine_fc, "EARLIER.001").is_ok_and(|e| e.0.first_cluster() == top);
        dots &= fs.dotdot(top) == Some(if new { mine_fc } else { homes });
        let base = if new { alloc::format!("{}/EARLIER.001", h) } else { alloc::format!("{}/{}", h.rsplit_once('/').map_or("", |x| x.0), k.leaf) };
        kept_all &= files_in(&base).iter().all(|p| mt.read(p, 0, 4).is_ok_and(|b| b.len() == 1));
        let who = files_in(&base).iter().all(|p| reads(p, &me) == new && !reads(p, STRANGER) && !reads(p, "anon"));
        each.push_str(&alloc::format!(" cut{}={}", c, match (stopped && mended && who, old, new) { (true, true, false) => "parked", (true, false, true) => "given", _ => "BROKEN" }));
        if new {
            sweep(mt, &base);
        }
    }
    if kept_named(OLD).is_none() {
        laid &= lay_old(mt).is_some();
    }
    let said = give();
    let files = files_in(&alloc::format!("{}/EARLIER.001", h));
    let mine = files.iter().filter(|p| reads(p, &me)).count();
    let ok = laid && each == " cut1=parked cut2=parked cut3=given cut4=given" && dots && kept_all && said.is_ok() && mine == files.len();
    t.leg("fat-give", ok, 0, &alloc::format!("{} files_kept={} dotdot={} receiver={}/{} said={:?}", each.trim_start(), kept_all, if dots { "ok" } else { "WRONG" }, mine, files.len(), said));
    users::given_say(uid);
    sweep(mt, &alloc::format!("{}/EARLIER.001", h));

    // steps 8 and 9
    let was = lay_old(mt);
    let new = |n: &str| kept_named(OLD).map(|k| kept_apply(&k.leaf, Choice::New(String::from(n), Some(pw.to_vec())))).unwrap_or(Err(KeptNo::Gone));
    let planted = fs.create_dir(homes, NEW).is_ok();
    let taken = planted && new(NEW) == Err(KeptNo::NameTaken) && users::id_of(NEW.as_bytes()).is_none();
    let _ = fs.remove_dir(homes, NEW);
    prompt_leg(t, pw);
    new_fail(mt, t, || new(NEW));
    let made = by_worker(t, Choice::New(String::from(NEW), Some(pw.to_vec())));
    new_leg(mt, t, was, taken, made);
    let laid = lay_old(mt).is_some();
    let r = kept_named(OLD).map(|k| kept_apply(&k.leaf, Choice::Trash)).unwrap_or(Err(KeptNo::Gone));
    trash_leg(mt, t, laid, r);
    log_leg(mt, t);
}

/// Step 10: the questions as Settings posts them.
fn ui(t: &mut Tally) {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        let offers = pathauth_core::Offers { back: Back::Unchecked, give: true, new: true, trash: true };
        let k = Kept { leaf: String::from("00000000.000"), native: false, aside: true, name: String::from(OLD), uid: 0, time: 0, owner: Some(String::from(USER)), offers };
        let (def, ret, esc, acts) = crate::video::settings::kept::probe(&k);
        t.leg("ui", def && ret && esc && acts, 0, &alloc::format!("default={} return={} esc={} button={}", if def { "cancel" } else { "ACTION" }, if ret { "nothing" } else { "ACTS" }, if esc { "nothing" } else { "ACTS" }, if acts { "acts" } else { "DEAD" }));
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        let _ = t;
        serial_println!("[heldhome] ui skip (this build has no Settings window)");
    }
}
