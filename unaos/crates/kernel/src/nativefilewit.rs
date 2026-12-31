//! CHARTER: Kernel — kernel-by-ruling (R90: the witness of the kernel's file calls for native programs: `tests nativefile`)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NATIVEFILE: `tests nativefile`. APPS/FILES.ELF (crates/user-files) is launched as the person at the desk, `files legs <folder>`
//! in a fresh folder of their home: it uses every call of una-abi's NATIVEFILE block, says the first wrong step of a leg and ends
//! with `ran << 15 | passed`, one bit a leg in [`LEGS`]' order. Two legs are the kernel's own: `left` (nothing is left of the open
//! files that were removed) and `kill` (a program killed while it waits for a key with a removed file open: its handles go, and the
//! file with them).
//!
//! Wire: `:: NATIVEFILE: <leg>=<ok|FAIL|not-run> ... orphans=<before>/<after> -> <PASS|FAIL|NOT RUN reason=...> ::`. PASS needs
//! every leg to have run and passed. A leg that did not run makes it NOT RUN, unless another one failed.

use crate::arch::syscall::{self as sc, BgPoll};
use crate::fs::openobj::ORPHANS;
use crate::fs::vfs::MountTable;
use alloc::string::{String, ToString};

const PATH: &str = "/apps/FILES.ELF";
/// The program's legs, in the order of their bits (crates/user-files/src/main.rs).
const LEGS: [&str; 15] = [
    "start", "folder", "open", "rw", "append", "two", "stat", "length", "dup", "folders", "list", "many", "replace", "remove", "console",
];
const RAN_SHIFT: u32 = 15;
const _: () = assert!(LEGS.len() <= RAN_SHIFT as usize);
/// As in the program.
const WORDS: usize = 3000;
const RUN_MS: u64 = 240_000;
const STEP_MS: u64 = 15_000;

fn wait(ms: u64, f: impl Fn() -> bool) -> bool {
    let t0 = crate::arch::ms();
    while crate::arch::ms().saturating_sub(t0) < ms {
        if f() {
            return true;
        }
        crate::arch::sched::yield_now();
    }
    f()
}

/// Register `tests nativefile` once.
pub fn ensure() {
    static DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !DONE.swap(true, core::sync::atomic::Ordering::AcqRel) {
        crate::tests::register_root("nativefile", selftest);
        crate::tests::register_root("filesfat", fat_selftest);
        crate::tests::register_root("firstwrite", first_selftest);
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        crate::tests::register_root("tempdir", temp_selftest);
        crate::tests::register_root("filelock", lock_selftest);
        crate::tests::register_root("stdcheck", std_selftest);
        #[cfg(feature = "witness")]
        crate::tests::register_root("fatover", crate::fs::fat::nameover::fixture::selftest);
    }
}

/// Files without a name that a program still has open.
fn orphans(t: &MountTable) -> usize {
    t.read_dir(ORPHANS).map_or(0, |v| v.iter().filter(|e| e.name != "." && e.name != "..").count())
}

/// `/apps/FILES.ELF <mode> <dir>` to its end: its exit status, or why there is none.
fn run_legs(bytes: &[u8], mode: &str, dir: &str) -> Result<u32, &'static str> {
    // More words than the argument page can hold.
    let args = b"files\0".iter().copied().chain((0..WORDS).flat_map(|i| [b'w', b'a' + (i % 26) as u8, 0])).collect();
    run(bytes, &["files", mode, dir], crate::startinfo::StartInfo {
        env: b"A=1\0LONG=a\nb =\0\0".to_vec(),
        args,
        folder: Some("/".to_string()),
        program: Some(PATH.to_string()),
    })
}

/// A program to its end, with `info` as the spawn call will record it.
fn run(bytes: &[u8], argv: &[&str], info: crate::startinfo::StartInfo) -> Result<u32, &'static str> {
    let (pid, slot, _) = sc::spawn_user_image_bg_argv(bytes, argv)?;
    crate::startinfo::set(slot as usize, info);
    wait(RUN_MS, || !matches!(sc::bg_poll(pid, false), BgPoll::Running));
    match sc::bg_poll(pid, true) {
        BgPoll::Exited(s) => Ok(s as u32),
        BgPoll::Running => {
            serial_println!("[files] {} still running after {} ms: {}", argv[0], RUN_MS, sc::bg_kill(pid, slot));
            Err("the program did not end")
        }
        BgPoll::Faulted => Err("the program faulted"),
        _ => Err("the program is gone without a status"),
    }
}

/// The whole file, if it is there.
fn file(mt: &MountTable, p: &str) -> Option<alloc::vec::Vec<u8>> {
    let st = mt.stat(p).ok()?;
    mt.read(p, 0, st.size as usize).ok().filter(|b| !b.is_empty() && b.len() as u64 == st.size)
}

/// `files hold <dir>` until its file has no name, then killed: the file goes with it.
fn kill_holding(t: &MountTable, bytes: &[u8], dir: &str, base: usize) -> Option<bool> {
    let (pid, slot, _) = sc::spawn_user_image_bg_argv(bytes, &["files", "hold", dir]).ok()?;
    let held = wait(STEP_MS, || orphans(t) > base);
    let said = sc::bg_kill(pid, slot);
    let _ = sc::bg_poll(pid, true);
    let freed = wait(STEP_MS, || orphans(t) == base);
    serial_println!("[files] leg=kill held={} freed={} kill=\"{}\"", held as u8, freed as u8, said);
    held.then_some(freed)
}

#[cfg(not(feature = "login"))]
fn home() -> Option<(String, String)> {
    None
}
/// The person at the desk, and their home.
#[cfg(feature = "login")]
fn home() -> Option<(String, String)> {
    let who = crate::fs::pathauth::session_principal()?;
    let (name, _) = who.strip_prefix("user:")?.rsplit_once('#')?;
    let mut b = [0u8; crate::fs::users::HOME_MAX];
    let n = crate::fs::users::home_of(name.as_bytes(), &mut b)?;
    let home = core::str::from_utf8(&b[..n]).ok()?.trim_end_matches('/').to_string();
    Some((who, home))
}

/// The same legs on a disk that is busy again and again: the program sees the same answers, later. `None`: no call was refused.
#[cfg(all(feature = "witness", any(target_arch = "aarch64", feature = "unafs")))]
fn busy_leg(mt: &MountTable, bytes: &[u8], home: &str, who: &str, base: usize, quiet: &Result<u32, &'static str>) -> Option<bool> {
    let mut fx = crate::fs::fixture::Fx::open_as(mt, home, "FILESBSY", who).ok()?;
    let flaky = crate::fs::unafs::writeheal::flaky::Flaky::start();
    let t0 = crate::arch::ms();
    let b = run_legs(bytes, "legs", fx.dir());
    let (n, ms) = (flaky.refused(), crate::arch::ms() - t0);
    drop(flaky);
    fx.own_tree(mt);
    fx.close(mt);
    serial_println!("[files] leg=busy refused={} ms={} status={:x?}", n, ms, b);
    (n > 0 && wait(STEP_MS, || orphans(mt) == base)).then(|| b == *quiet)
}
/// This build has no UnaFS whose writes could be refused.
#[cfg(not(all(feature = "witness", any(target_arch = "aarch64", feature = "unafs"))))]
fn busy_leg(_: &MountTable, _: &[u8], _: &str, _: &str, _: usize, _: &Result<u32, &'static str>) -> Option<bool> {
    None
}

fn selftest() {
    let not_run = |why: &str| serial_println!(":: NATIVEFILE: -> NOT RUN reason={} ::", why);
    let mt = crate::shell::vfs_mount_table();
    let Some((who, home)) = home() else { return not_run("nobody is logged in, and a program that is nobody's may write nowhere") };
    let Ok(st) = mt.stat(PATH) else { return not_run("no /apps/FILES.ELF on this volume") };
    let bytes = match mt.read(PATH, 0, st.size as usize) {
        Ok(b) if b.len() as u64 == st.size => b,
        _ => return not_run("/apps/FILES.ELF could not be read"),
    };
    let mut fx = match crate::fs::fixture::Fx::open_as(&mt, &home, "FILESTST", &who) {
        Ok(fx) => fx,
        Err(why) => return not_run(&why),
    };
    let base = orphans(&mt);
    let r = run_legs(&bytes, "legs", fx.dir());
    let left = wait(STEP_MS, || orphans(&mt) == base);
    let busy = r.is_ok().then(|| busy_leg(&mt, &bytes, &home, &who, base, &r)).flatten();
    let kill = r.is_ok().then(|| kill_holding(&mt, &bytes, fx.dir(), base)).flatten();
    let after = orphans(&mt);
    fx.own_tree(&mt);
    fx.close(&mt);
    let status = match r {
        Ok(s) => s,
        Err(why) => return not_run(why),
    };

    let (ran, passed) = (status >> RAN_SHIFT, status & ((1 << RAN_SHIFT) - 1));
    let program = LEGS.iter().enumerate().map(|(i, n)| (*n, (ran >> i & 1 == 1).then_some(passed >> i & 1 == 1)));
    let (mut line, bad, missing) = verdict(program.chain([("left", Some(left)), ("busy", busy), ("kill", kill)]));
    line.push_str(&alloc::format!("orphans={}/{} ", base, after));
    match (bad, missing) {
        (true, _) => serial_println!(":: NATIVEFILE: {}-> FAIL ::", line),
        (false, Some(leg)) => serial_println!(":: NATIVEFILE: {}-> NOT RUN reason=leg {} did not run ::", line, leg),
        (false, None) => serial_println!(":: NATIVEFILE: {}-> PASS ::", line),
    }
}

/// `<leg>=<ok|FAIL|not-run> ` for each; did one fail; the first that did not run.
fn verdict(legs: impl Iterator<Item = (&'static str, Option<bool>)>) -> (String, bool, Option<&'static str>) {
    let (mut line, mut bad, mut missing) = (String::new(), false, None);
    for (name, r) in legs {
        let word = match r {
            Some(true) => "ok",
            Some(false) => "FAIL",
            None => "not-run",
        };
        bad |= r == Some(false);
        if r.is_none() && missing.is_none() {
            missing = Some(name);
        }
        line.push_str(&alloc::format!("{}={} ", name, word));
    }
    (line, bad, missing)
}

/// `tests firstwrite`: with nobody signed in, the first write that anybody asks for in this boot is a program's, in the public
/// scratch folder, which the kernel has not made yet. It must be let in there, and still not into the kernel's own folder above.
fn first_selftest() {
    let not_run = |why: &str| serial_println!(":: FIRSTWRITE: -> NOT RUN reason={} ::", why);
    let mt = crate::shell::vfs_mount_table();
    if !matches!(mt.volume_name("/"), Ok(v) if v == "native") {
        return not_run("the root is not a UnaFS volume");
    }
    if crate::fs::pathauth::session_principal().is_some() {
        return not_run("somebody is signed in");
    }
    if crate::fs::pathauth::stamp_asked() {
        return not_run("not the first write of this boot: the kernel's folders are stamped already");
    }
    let bytes = match mt.stat(PATH).and_then(|st| mt.read(PATH, 0, st.size as usize)) {
        Ok(b) if !b.is_empty() => b,
        _ => return not_run("/apps/FILES.ELF could not be read"),
    };
    let new = !crate::fs::pathauth::stamp_asked() && mt.stat(pathauth_core::PUBLIC_SCRATCH).is_err();
    let (mine, above) = (alloc::format!("{}/FIRSTWRT.TST", pathauth_core::PUBLIC_SCRATCH), "/var/FIRSTWRT.TST");
    let run1 = |p: &str| run(&bytes, &["files", "first", p], crate::startinfo::StartInfo { env: b"\0".to_vec(), args: b"files\0".to_vec(), folder: Some("/".to_string()), program: Some(PATH.to_string()) });
    let (a, b) = (run1(&mine), run1(above));
    let there = file(&mt, &mine).is_some_and(|b| b == b"first");
    let kept_out = mt.stat(above).is_err();
    for p in [mine.as_str(), above] {
        let _ = mt.unlink(p, crate::fs::vfs::KERNEL_PRINCIPAL);
    }
    let (Ok(a), Ok(b)) = (a, b) else { return not_run("the program did not end by itself") };
    let ok = a == 0 && there && b == 13 && kept_out;
    serial_println!(":: FIRSTWRITE: scratch_was_absent={} scratch=errno {} file={} var=errno {} kept_out={} -> {} ::", new as u8, a, there as u8, b, kept_out as u8, if ok { "PASS" } else { "FAIL" });
}

/// `tests tempdir`: a program's folder for temporary files. `ask`: the program gets the one of whom it runs for and can write there.
/// `apart`: two principals make the same name each in their own, and see and remove nothing in the other's. `swept`: the boot's step
/// empties a folder with folders in it. `reboot`: what the test left in nobody's folder in an earlier boot is gone in this one; the
/// first boot of a disk can only leave it, so the test is to be run in two boots.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn temp_selftest() {
    use crate::fs::tempdir;
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as K};
    const LEFT: &str = "/var/tmp/anon/FILESLFT.TST";
    const MARK: &str = "/var/tmp/FILESLFT.TST"; // straight in /var/tmp, which stays: this disk had the test before
    static THIS_BOOT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    let not_run = |why: &str| serial_println!(":: TEMPDIR: -> NOT RUN reason={} ::", why);
    let mt = crate::shell::vfs_mount_table();
    if !matches!(mt.volume_name("/"), Ok(v) if v == "native") {
        return not_run("the root is not a UnaFS volume");
    }
    let Some(bytes) = file(&mt, PATH) else { return not_run("/apps/FILES.ELF could not be read") };
    let who = crate::fs::pathauth::session_principal().unwrap_or_else(|| "anon".to_string());

    let info = crate::startinfo::StartInfo { env: b"\0".to_vec(), args: b"files\0".to_vec(), folder: Some("/".to_string()), program: Some(PATH.to_string()) };
    let said = run(&bytes, &["files", "temp"], info);
    let mine = tempdir::of(&mt, &who).unwrap_or_default();
    let made = alloc::format!("{}/FILES.TST", mine);
    let ask = said.ok().map(|s| s == 0 && !mine.is_empty() && file(&mt, &made).as_deref() == Some(mine.as_bytes()));
    let _ = mt.unlink(&made, K);

    let (a, b) = ("user:filesta#9001", "user:filestb#9002");
    let (da, db) = (tempdir::of(&mt, a), tempdir::of(&mt, b));
    let mut line = alloc::format!("who={} folder={} asked={:?} a={:?} b={:?} ", who, mine, said, da, db);
    let (mut apart, mut swept) = (None, None);
    if let (Ok(da), Ok(db)) = (da, db) {
        let (fa, fb) = (alloc::format!("{}/x", da), alloc::format!("{}/x", db));
        let each = mt.create(&fa, NodeKind::File, a).is_ok() && mt.create(&fb, NodeKind::File, b).is_ok();
        let across = mt.create(&fa, NodeKind::File, b).is_err() && mt.create(&alloc::format!("{}/y", da), NodeKind::File, b).is_err();
        let unseen = mt.list_as(&da, b).is_err() && mt.open_read(&fa, b).is_err() && mt.list_as(&da, "anon").is_err();
        let kept = mt.unlink(&fa, b).is_err() && mt.rename_over(&fb, &fa, b, b, crate::fs::vfs::Keep::Program).is_err() && mt.stat(&fa).is_ok();
        line.push_str(&alloc::format!("each={} across={} unseen={} kept={} ", each as u8, across as u8, unseen as u8, kept as u8));
        apart = Some(each && across && unseen && kept);

        let deep = alloc::format!("{}/d/e", da);
        let laid = mt.create(&alloc::format!("{}/d", da), NodeKind::Dir, a).is_ok() && mt.create(&deep, NodeKind::Dir, a).is_ok() && mt.create(&alloc::format!("{}/z", deep), NodeKind::File, a).is_ok();
        if laid {
            for d in [&da, &db] {
                tempdir::boot_step(&mt, d.rsplit('/').next());
            }
            let away = mt.stat(&da).is_err() && mt.stat(&db).is_err();
            let n = tempdir::drop_old(&mt);
            let none = mt.read_dir("/var/tmp").is_ok_and(|v| !v.iter().any(|e| e.name.starts_with(".gone-")));
            // a: its folder, x, d, d/e, d/e/z; b: its folder, x
            line.push_str(&alloc::format!("away={} removed={}/7 none_left={} ", away as u8, n, none as u8));
            swept = Some(away && n == 7 && none);
        }
    }

    use core::sync::atomic::Ordering::AcqRel;
    let mut reboot = None;
    if !THIS_BOOT.swap(true, AcqRel) {
        reboot = mt.stat(MARK).is_ok().then(|| mt.stat(LEFT).is_err());
        let _ = (mt.create(MARK, NodeKind::File, K), mt.create(LEFT, NodeKind::File, "anon"));
    }
    let left = mt.stat(MARK).is_ok() && mt.stat(LEFT).is_ok();
    line.push_str(&alloc::format!("left_for_next_boot={} ", left as u8));
    let (words, bad, missing) = verdict([("ask", ask), ("apart", apart), ("swept", swept), ("reboot", reboot)].into_iter());
    match (bad || !left, missing) {
        (true, _) => serial_println!(":: TEMPDIR: {}{}-> FAIL ::", line, words),
        (false, Some(leg)) => serial_println!(":: TEMPDIR: {}{}-> NOT RUN reason=leg {} did not run ::", line, words, leg),
        (false, None) => serial_println!(":: TEMPDIR: {}{}-> PASS ::", line, words),
    }
}

/// The program's legs that a FAT disk can be asked for (`FAT_LEGS` there).
const FAT_LEGS: [&str; 9] = ["open", "rw", "append", "stat", "length", "dup", "folders", "many", "replace"];

/// `tests filesfat`: the same program as the person, in a fresh folder of the removable FAT disk that is there.
fn fat_selftest() {
    let not_run = |why: &str| serial_println!(":: FILESFAT: -> NOT RUN reason={} ::", why);
    let mt = crate::shell::vfs_mount_table();
    let Some((who, _)) = home() else { return not_run("nobody is logged in, and a program that is nobody's may write nowhere") };
    let Some(vol) = crate::fs::removable::mounted_names().into_iter().find(|n| crate::fs::removable::source_named(n).is_some_and(|s| crate::fs::fat::mount_source(s).is_ok())) else {
        return not_run("no removable FAT disk");
    };
    let bytes = match mt.stat(PATH).and_then(|st| mt.read(PATH, 0, st.size as usize)) {
        Ok(b) if !b.is_empty() => b,
        _ => return not_run("/apps/FILES.ELF could not be read"),
    };
    let mut fx = match crate::fs::fixture::Fx::open_as(&mt, &alloc::format!("/volumes/{}", vol), "FILESFAT", &who) {
        Ok(fx) => fx,
        Err(why) => return not_run(&why),
    };
    let r = run_legs(&bytes, "fat", fx.dir());
    fx.own_tree(&mt);
    fx.close(&mt);
    let status = match r {
        Ok(s) => s,
        Err(why) => return not_run(why),
    };
    let (ran, passed) = (status >> RAN_SHIFT, status & ((1 << RAN_SHIFT) - 1));
    let legs = LEGS.iter().enumerate().filter(|(_, n)| FAT_LEGS.contains(n));
    let (line, bad, missing) = verdict(legs.map(|(i, n)| (*n, (ran >> i & 1 == 1).then_some(passed >> i & 1 == 1))));
    match (bad, missing) {
        (true, _) => serial_println!(":: FILESFAT: {}-> FAIL ::", line),
        (false, Some(leg)) => serial_println!(":: FILESFAT: {}-> NOT RUN reason=leg {} did not run ::", line, leg),
        (false, None) => serial_println!(":: FILESFAT: {}-> PASS ::", line),
    }
}

/// The program's legs of `files more`.
const MORE: [&str; 10] = ["volume", "lock", "times", "flags", "at-open", "at-stat", "at-remove", "at-make", "at-rename", "rename-new"];

/// `tests filelock`: `files more` in the person's home and, where there is one, on the removable FAT disk; and what a kill leaves of a
/// lock: a holder's goes to who waits, a waiter leaves no place in the line.
fn lock_selftest() {
    use crate::fs::filelock::count;
    let not_run = |why: &str| serial_println!(":: FILELOCK: -> NOT RUN reason={} ::", why);
    let mt = crate::shell::vfs_mount_table();
    let Some((who, home)) = home() else { return not_run("nobody is logged in, and a program that is nobody's may write nowhere") };
    let Some(bytes) = file(&mt, PATH) else { return not_run("/apps/FILES.ELF could not be read") };
    let fat = crate::fs::removable::mounted_names().into_iter().find(|n| crate::fs::removable::source_named(n).is_some_and(|s| crate::fs::fat::mount_source(s).is_ok()));
    let fat = fat.map(|n| alloc::format!("/volumes/{}", n));
    let base = count();
    let (mut line, mut bad) = (String::new(), false);
    for (vol, at) in [("unafs", &home)].into_iter().chain(fat.as_ref().map(|f| ("fat", f))) {
        let mut fx = match crate::fs::fixture::Fx::open_as(&mt, at, "FILELOCK", &who) {
            Ok(fx) => fx,
            Err(why) => return not_run(&why),
        };
        let r = run_legs(&bytes, if vol == "fat" { "fatmore" } else { "more" }, fx.dir());
        let killed = (vol == "unafs").then(|| lock_kills(&mt, &bytes, fx.dir(), base));
        fx.own_tree(&mt);
        fx.close(&mt);
        let status = match r {
            Ok(s) => s,
            Err(why) => return not_run(why),
        };
        let (ran, passed) = (status >> RAN_SHIFT, status);
        let legs = MORE.iter().enumerate().map(|(i, n)| (*n, (ran >> i & 1 == 1).then_some(passed >> i & 1 == 1)));
        let (words, b, missing) = verdict(legs.chain(killed.into_iter().flatten()));
        if let (false, Some(leg)) = (b, missing) {
            serial_println!("[files] {}: {}", vol, words);
            return not_run(leg);
        }
        bad |= b;
        line.push_str(&alloc::format!("{}: {}", vol, words));
    }
    let left = wait(STEP_MS, || count() == base);
    bad |= !left;
    line.push_str(&alloc::format!("left={} locks={:?}/{:?} ", if left { "ok" } else { "FAIL" }, base, count()));
    match (bad, &fat) {
        (true, _) => serial_println!(":: FILELOCK: {}-> FAIL ::", line),
        (false, None) => serial_println!(":: FILELOCK: {}-> NOT RUN reason=no removable FAT disk ::", line),
        (false, Some(_)) => serial_println!(":: FILELOCK: {}-> PASS ::", line),
    }
}

/// One program holds the lock, two wait; a waiter is killed, then the holder. The other waiter writes its byte, and nothing is left.
fn lock_kills(mt: &MountTable, bytes: &[u8], dir: &str, base: (usize, usize)) -> [(&'static str, Option<bool>); 2] {
    use crate::fs::filelock::count;
    let none = [("kill-waiter", None), ("kill-holder", None)];
    let p = alloc::format!("{}/killed", dir);
    let who = home().map(|h| h.0).unwrap_or_default();
    if mt.create(&p, crate::fs::vfs::NodeKind::File, &who).is_err() {
        return none;
    }
    let start = |mode: &str| sc::spawn_user_image_bg_argv(bytes, &["files", mode, &p]).ok();
    let there = |b: &[u8]| file(mt, &p).as_deref() == Some(b);
    let Some(holder) = start("keep") else { return none };
    let held = wait(STEP_MS, || there(b"k"));
    let first = start("wait");
    let one = wait(STEP_MS, || count() == (base.0 + 1, base.1 + 1));
    let second = start("wait");
    let two = wait(STEP_MS, || count() == (base.0 + 1, base.1 + 2));
    let end = |p: Option<(u64, u64, u64)>| p.map(|(pid, slot, _)| (sc::bg_kill(pid, slot), sc::bg_poll(pid, true)));
    let ready = held && one && two;
    end(first.map(|(a, b, c)| (a as u64, b as u64, c as u64)));
    let waiter = wait(STEP_MS, || count() == (base.0 + 1, base.1 + 1)) && there(b"k");
    end(Some((holder.0 as u64, holder.1 as u64, holder.2 as u64)));
    let goes = wait(STEP_MS, || there(b"kx")) && wait(STEP_MS, || count() == base);
    if !goes {
        end(second.map(|(a, b, c)| (a as u64, b as u64, c as u64)));
    } else if let Some((pid, ..)) = second {
        wait(STEP_MS, || !matches!(sc::bg_poll(pid, false), BgPoll::Running));
        let _ = sc::bg_poll(pid, true);
    }
    serial_println!("[files] leg=lock-kills held={} waiting={}/{} waiter={} holder={}", held as u8, one as u8, two as u8, waiter as u8, goes as u8);
    [("kill-waiter", ready.then_some(waiter)), ("kill-holder", ready.then_some(goes))]
}

/// What this kernel has, for `std-check` (its own words: unaos/crates/user-std-check).
const STD_CALLS: &str = "82,91,92,94,100,106,107,109,110,111,113,114,115,117,118,119,120";

/// `tests stdcheck`: Rust's own std on this kernel. The program says itself whether the kernel lacks exactly what it was told.
fn std_selftest() {
    const CHECK: &str = "/apps/std-check.ELF";
    const CHILD: &str = "/apps/std-child.ELF";
    let not_run = |why: &str| serial_println!(":: STDCHECK: -> NOT RUN reason={} ::", why);
    let mt = crate::shell::vfs_mount_table();
    let Some((_, home)) = home() else { return not_run("nobody is logged in, and a program that is nobody's may write nowhere") };
    let Some(bytes) = file(&mt, CHECK) else { return not_run("no /apps/std-check.ELF on this volume: it is built with unaos/std") };
    if file(&mt, CHILD).is_none() {
        return not_run("no /apps/std-child.ELF on this volume");
    }
    let argv = [CHECK, CHILD, STD_CALLS];
    let args = argv.iter().flat_map(|w| w.bytes().chain([0])).collect();
    let info = crate::startinfo::StartInfo { env: b"HOME=/\0".to_vec(), args, folder: Some(home), program: Some(CHECK.to_string()) };
    match run(&bytes, &argv, info) {
        Ok(status) => serial_println!(":: STDCHECK: calls={} exit={} -> {} ::", STD_CALLS, status, if status == 0 { "PASS" } else { "FAIL" }),
        Err(why) => not_run(why),
    }
}
