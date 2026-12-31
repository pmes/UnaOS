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
        #[cfg(feature = "witness")]
        crate::tests::register_root("fatover", crate::fs::fat::nameover::fixture::selftest);
    }
}

/// Files without a name that a program still has open.
fn orphans(t: &MountTable) -> usize {
    t.read_dir(ORPHANS).map_or(0, |v| v.iter().filter(|e| e.name != "." && e.name != "..").count())
}

/// `files legs <dir>` to its end: its exit status, or why there is none.
fn run_legs(bytes: &[u8], mode: &str, dir: &str) -> Result<u32, &'static str> {
    let (pid, slot, _) = sc::spawn_user_image_bg_argv(bytes, &["files", mode, dir])?;
    // What the spawn call will record; the program waits for it. More words than the argument page can hold.
    let args = b"files\0".iter().copied().chain((0..WORDS).flat_map(|i| [b'w', b'a' + (i % 26) as u8, 0])).collect();
    crate::startinfo::set(slot as usize, crate::startinfo::StartInfo {
        env: b"A=1\0LONG=a\nb =\0\0".to_vec(),
        args,
        folder: Some("/".to_string()),
        program: Some(PATH.to_string()),
    });
    wait(RUN_MS, || !matches!(sc::bg_poll(pid, false), BgPoll::Running));
    match sc::bg_poll(pid, true) {
        BgPoll::Exited(s) => Ok(s as u32),
        BgPoll::Running => {
            serial_println!("[files] legs still running after {} ms: {}", RUN_MS, sc::bg_kill(pid, slot));
            Err("the program did not end")
        }
        BgPoll::Faulted => Err("the program faulted"),
        _ => Err("the program is gone without a status"),
    }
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
    let (mut line, bad, missing) = verdict(program.chain([("left", Some(left)), ("kill", kill)]));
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
