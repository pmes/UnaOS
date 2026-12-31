//! CHARTER: Kernel — kernel-by-ruling (R142: the syscall boundary; B521 RING3EXEC: the witness of SYS_WAIT_PID, a kernel call: `tests waitpid`)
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
//!
//! CHILDIO: `tests childio`, the same for SYS_SPAWN_REQ, SYS_PIPE, SYS_POLL, SYS_STOP_HANDLE and SYS_STOP, and on x86 `ctrlc`,
//! the key's way to a foreground program: `waitpid io`, the legs [`IO_LEGS`], and
//! `:: CHILDIO: <leg>=<ok|FAIL|not-run> ... -> <PASS|FAIL|NOT RUN reason=...> ::`.

use crate::arch::syscall::{self as sc, BgPoll};
use crate::waitpid::{counts, Counts};
use alloc::string::String;

const PATH: &str = "/apps/WAITPID.ELF";
/// The program's legs, in the order of their bits (crates/user-waitpid/src/main.rs).
const LEGS: [&str; 16] = [
    "zero", "big", "nohang", "block", "twice", "stranger", "pointer", "flags", "killed", "fault", "reuse", "pipe",
    "threads", "leave", "relay", "usage",
];
/// The status packs `ran` above `passed`, this many bits each.
const RAN_SHIFT: u32 = 16;
const _: () = assert!(LEGS.len() <= RAN_SHIFT as usize && IO_LEGS.len() <= IO_RAN_SHIFT as usize);
const IO_LEGS: [&str; 16] = ["full", "apart", "closed", "gone", "broken", "inherit", "poll", "started", "refused", "killed", "console", "extra", "told", "untold", "window", "named"];
const IO_RAN_SHIFT: u32 = 16;
/// Records the program's children leave behind by ending first: `nest` one, `leave` three.
const LEFT_BEHIND: u64 = 4;
/// The whole run of legs, and one step of the kernel's own legs.
const RUN_MS: u64 = 60_000;
const STEP_MS: u64 = 5_000;
/// Under the 3 s its child naps: a record freed in this time went with its parent, not with the child.
const FREED_MS: u64 = 1_500;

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
        crate::tests::register_root("childio", childio);
    }
}

/// `waitpid <part>` to its end: its exit status, or why there is none.
fn run_legs(bytes: &[u8], part: &str) -> Result<u32, &'static str> {
    let (pid, slot, _) = sc::spawn_program(PATH, bytes, &["waitpid", part])?;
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
    let (pid, slot, _) = sc::spawn_user_image_bg_argv(bytes, &["waitpid", "waiter"]).ok()?;
    let parked = wait(STEP_MS, || counts().parks > base.parks && counts().live > base.live);
    let said = sc::bg_kill(pid, slot);
    let _ = sc::bg_poll(pid, true);
    let freed = wait(FREED_MS, || counts().live <= base.live);
    serial_println!("[waitpid] leg=killwait parked={} freed={} kill=\"{}\"", parked as u8, freed as u8, said);
    parked.then_some(said.starts_with("killed") && freed)
}

fn program() -> Result<alloc::vec::Vec<u8>, &'static str> {
    let mt = crate::shell::vfs_mount_table();
    let full = crate::shell::vfs_path(PATH);
    let Ok(st) = mt.stat(&full) else { return Err("no /apps/WAITPID.ELF on this volume") };
    match mt.read(&full, 0, st.size as usize) {
        Ok(b) if b.len() as u64 == st.size => Ok(b),
        _ => Err("/apps/WAITPID.ELF could not be read"),
    }
}

type Leg = (&'static str, Option<bool>);

/// Each of `names` with its bit of `status`.
fn program_legs(names: &'static [&'static str], status: u32, shift: u32) -> impl Iterator<Item = Leg> {
    names.iter().enumerate().map(move |(i, n)| (*n, (status >> shift >> i & 1 == 1).then_some(status >> i & 1 == 1)))
}

/// The line of the test `name`: each leg, `rest`, and what they come to.
fn verdict(name: &str, legs: impl Iterator<Item = Leg>, rest: &str) {
    let mut line = String::new();
    let (mut bad, mut missing) = (false, None);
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
    line.push_str(rest);
    match (bad, missing) {
        (true, _) => serial_println!(":: {}: {}-> FAIL ::", name, line),
        (false, Some(leg)) => serial_println!(":: {}: {}-> NOT RUN reason=leg {} did not run ::", name, line, leg),
        (false, None) => serial_println!(":: {}: {}-> PASS ::", name, line),
    }
}

/// What Ctrl-C in the shell window calls while `run` waits: a program that wants to be told is, and ends by itself; one that
/// does not is ended.
#[cfg(target_arch = "x86_64")]
fn ctrl_c(bytes: &[u8]) -> Option<bool> {
    fn key(_: usize) {
        if wait(STEP_MS, sc::fg_live) {
            crate::arch::sched::sleep_ms(700); // the program has opened its handle
            sc::fg_interrupt();
        }
    }
    let run = |part| {
        crate::arch::sched::spawn("ctrlc-key", key, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL);
        let t0 = crate::arch::ms();
        let r = sc::run_user_image_argv("waitpid", bytes, 20_000, &["waitpid", part]);
        (r.map(|r| r.0), crate::arch::ms() - t0)
    };
    let (told, t1) = run("once");
    let (ended, t2) = run("hold");
    let ok = matches!(told, Ok(sc::RunOutcome::Exited(41))) && matches!(ended, Ok(sc::RunOutcome::Timeout)) && t1 < 15_000 && t2 < 15_000;
    serial_println!("[childio] leg=ctrlc told_ms={} ended_ms={} ok={}", t1, t2, ok as u8);
    Some(ok)
}
#[cfg(not(target_arch = "x86_64"))]
fn ctrl_c(_: &[u8]) -> Option<bool> {
    None // no key reaches a running foreground program there
}

fn childio() {
    let done = program().and_then(|b| Ok((run_legs(&b, "io")?, ctrl_c(&b))));
    match done {
        Ok((status, key)) => {
            let rest = if key.is_none() && cfg!(target_arch = "aarch64") { "ctrlc=no-such-key-here " } else { "" };
            let key = (!cfg!(target_arch = "aarch64")).then_some(("ctrlc", key));
            verdict("CHILDIO", program_legs(&IO_LEGS, status, IO_RAN_SHIFT).chain(key), rest)
        }
        Err(why) => serial_println!(":: CHILDIO: -> NOT RUN reason={} ::", why),
    }
}

fn selftest() {
    let not_run = |why: &str| serial_println!(":: WAITPID: -> NOT RUN reason={} ::", why);
    let bytes = match program() {
        Ok(b) => b,
        Err(why) => return not_run(why),
    };
    let base = counts();
    let status = match run_legs(&bytes, "legs") {
        Ok(s) => s,
        Err(why) => return not_run(why),
    };
    let freed = wait(STEP_MS, || counts().live <= base.live && counts().dropped >= base.dropped + LEFT_BEHIND);
    let killwait = kill_waiting(&bytes, &counts());

    let now = counts();
    let rest = alloc::format!("parks={} live={}/{} ", now.parks - base.parks, base.live, now.live);
    let legs = program_legs(&LEGS, status, RAN_SHIFT).chain([("freed", Some(freed)), ("killwait", killwait)]);
    verdict("WAITPID", legs, &rest);
}
