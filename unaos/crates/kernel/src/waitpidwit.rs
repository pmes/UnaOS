//! CHARTER: Kernel — kernel-by-ruling (the witness of SYS_WAIT_PID, a kernel call: `tests waitpid`)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! WAITPID: `tests waitpid`. APPS/WAITPID.ELF (crates/user-waitpid) is launched as `waitpid legs`: it starts itself again
//! as every child it needs, asks SYS_WAIT_PID about each, says one `[waitpid] leg=` line per answer and ends with
//! `ran << 15 | passed`, one bit a leg in [`LEGS`]' order. Two legs are the kernel's own: `freed` (the records of children
//! whose parent ended are gone, counted in the table) and `killwait` (a program killed while it sleeps in the call ends).
//!
//! Wire: `:: WAITPID: <leg>=<ok|FAIL|not-run> ... parks=<n> live=<before>/<after> -> <PASS|FAIL|NOT RUN reason=...> ::`.
//! PASS needs every leg to have run and passed. A leg that did not run makes it NOT RUN, unless another one failed.

use crate::arch::syscall::{self as sc, BgPoll};
use alloc::string::String;

const PATH: &str = "/apps/WAITPID.ELF";
/// The program's legs, in the order of their bits (crates/user-waitpid/src/main.rs).
const LEGS: [&str; 14] = [
    "zero", "big", "nohang", "block", "twice", "stranger", "pointer", "flags", "killed", "fault", "reuse", "pipe",
    "threads", "leave",
];
/// The status packs `ran` above `passed`, this many bits each.
const RAN_SHIFT: u32 = 15;
const _: () = assert!(LEGS.len() <= RAN_SHIFT as usize);
/// Records the program's children leave behind by ending first: `nest` one, `leave` three.
const LEFT_BEHIND: u64 = 4;
/// The whole run of legs, and one step of the kernel's own legs.
const RUN_MS: u64 = 60_000;
const STEP_MS: u64 = 5_000;
/// Under the 3 s its child naps: a record freed in this time went with its parent, not with the child.
const FREED_MS: u64 = 1_500;

/// What the record table says of itself.
struct Counts {
    live: u64,
    dropped: u64,
    parks: u64,
}

/// This kernel keeps no record of a program's children.
fn counts() -> Option<Counts> {
    None
}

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

/// Register `tests waitpid` once.
pub fn ensure() {
    static DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !DONE.swap(true, core::sync::atomic::Ordering::AcqRel) {
        crate::tests::register_root("waitpid", selftest);
    }
}

/// `waitpid legs` to its end: its exit status, or why there is none.
fn run_legs(bytes: &[u8]) -> Result<u32, &'static str> {
    let (pid, slot, _) = sc::spawn_user_image_bg_argv(bytes, &["waitpid", "legs"])?;
    wait(RUN_MS, || !matches!(sc::bg_poll(pid, false), BgPoll::Running));
    match sc::bg_poll(pid, true) {
        BgPoll::Exited(s) => Ok(s as u32),
        BgPoll::Running => {
            serial_println!("[waitpid] legs still running after {} ms: {}", RUN_MS, sc::bg_kill(pid, slot));
            Err("the program did not end")
        }
        BgPoll::Faulted => Err("the program faulted"),
        _ => Err("the program is gone without a status"),
    }
}

/// Launch `waitpid waiter`, let it fall asleep in the call, kill it: the kill is confirmed and its record goes with it.
fn kill_waiting(bytes: &[u8], base: &Counts) -> Option<bool> {
    let live = |max: u64| counts().is_some_and(|c| c.live <= max);
    let (pid, slot, _) = sc::spawn_user_image_bg_argv(bytes, &["waitpid", "waiter"]).ok()?;
    let parked = wait(STEP_MS, || counts().is_some_and(|c| c.parks > base.parks && c.live > base.live));
    let said = sc::bg_kill(pid, slot);
    let _ = sc::bg_poll(pid, true);
    let freed = wait(FREED_MS, || live(base.live));
    serial_println!("[waitpid] leg=killwait parked={} freed={} kill=\"{}\"", parked as u8, freed as u8, said);
    parked.then_some(said.starts_with("killed") && freed)
}

fn selftest() {
    let not_run = |why: &str| serial_println!(":: WAITPID: -> NOT RUN reason={} ::", why);
    let mt = crate::shell::vfs_mount_table();
    let full = crate::shell::vfs_path(PATH);
    let Ok(st) = mt.stat(&full) else { return not_run("no /apps/WAITPID.ELF on this volume") };
    let bytes = match mt.read(&full, 0, st.size as usize) {
        Ok(b) if b.len() as u64 == st.size => b,
        _ => return not_run("/apps/WAITPID.ELF could not be read"),
    };
    let base = counts();
    let status = match run_legs(&bytes) {
        Ok(s) => s,
        Err(why) => return not_run(why),
    };
    let (ran, passed) = (status >> RAN_SHIFT, status & ((1 << RAN_SHIFT) - 1));
    let freed = base.as_ref().map(|b| {
        wait(STEP_MS, || counts().is_some_and(|c| c.live <= b.live && c.dropped >= b.dropped + LEFT_BEHIND))
    });
    let killwait = counts().and_then(|now| kill_waiting(&bytes, &now));

    let mut line = String::new();
    let (mut bad, mut missing) = (false, None);
    let program = LEGS.iter().enumerate().map(|(i, n)| (*n, (ran >> i & 1 == 1).then_some(passed >> i & 1 == 1)));
    for (name, r) in program.chain([("freed", freed), ("killwait", killwait)]) {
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
    if let (Some(b), Some(n)) = (&base, counts()) {
        line.push_str(&alloc::format!("parks={} live={}/{} ", n.parks - b.parks, b.live, n.live));
    }
    match (bad, missing) {
        (true, _) => serial_println!(":: WAITPID: {}-> FAIL ::", line),
        (false, Some(leg)) => serial_println!(":: WAITPID: {}-> NOT RUN reason=leg {} did not run ::", line, leg),
        (false, None) => serial_println!(":: WAITPID: {}-> PASS ::", line),
    }
}
