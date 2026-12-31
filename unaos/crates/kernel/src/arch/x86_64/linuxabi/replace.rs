// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR11045): one pass of a system call, and in it the second part of `execve`: the caller's other threads end, the old program
//! goes, the new one is loaded. The first part, all that can be refused, is `proc.rs::execve`.

use super::{elf, proc, table::ProcInfo, sys, LinuxProc, BRK_BASE, CANON_MAX, MMAP_BASE};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

const EAGAIN: i64 = 11;
const ENOEXEC: i64 = 8;
/// What a program ends with that its loader could not start, on Linux.
const NOT_LOADED: i64 = 127 << 8;

/// What `execve` has found out, once, before it asks the caller's other threads to end (SR11045).
pub struct New {
    /// The task that calls.
    pub(super) task: u64,
    /// `arch::ms` when it asked the others first, 0 = not yet; and when it was last said that it waits.
    pub(super) asked: u64,
    pub(super) said: u64,
    pub(super) full: String,
    pub(super) args: Vec<String>,
    pub(super) envs: Vec<String>,
    pub(super) pin: crate::fs::openobj::ObjRef,
    /// `None`: a program for the loader.
    pub(super) img: Option<super::exec::Image>,
    /// For its record as the program's first thread, when it is another (SR11150).
    pub(super) first: Option<super::tab::Place<super::thread::Thr>>,
}

/// One pass of a system call, under the process's lock. What the call loop asks instead of `sys::handle`.
///
/// `execve` is in two parts. The first, `proc::execve`, does all that can fail, and changes nothing. What it found is kept, and the second,
/// [`replace`], asks the other threads to end: from there on there is no way back into the old program, whose threads may have held its locks.
/// So the passes that wait for them do nothing else, and what fails after them ends the program, as on Linux (SR11045): its pages cannot be had, or
/// a library is missing. That is said on its descriptor 2 (SR11126).
pub fn call(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64, nr: u64, a: [u64; 6]) -> i64 {
    if info.next(|n| n.is_none()) {
        let (nr, a) = if nr == 58 { (56, [super::loan::VFORK, 0, 0, 0, 0, 0]) } else { (nr, a) }; // `vfork()`
        let makes = matches!(nr, 56 | 435);
        if makes && let Some(r) = info.held() {
            return r; // it has made its child, and waits for it (SR11048)
        }
        let r = super::loan::with(info, p, |p| sys::handle(p, info, ktop, nr, a));
        if makes && r > 0 && let Some(r) = info.held() {
            return r;
        }
        if info.next(|n| n.is_none()) {
            return r;
        }
    }
    replace(p, info, ktop)
}

/// So often a line says that `execve` still waits, and for whom.
const SAY_MS: u64 = 10_000;

/// The second part: the caller's other threads end, then the old program does. `RETRY`: not all have left; the lock is given back meanwhile,
/// for some of them need it to leave (SR11042).
///
/// The wait has no bound, and nothing is told to the caller: there is no caller any more to go back to. A thread that it waits for has bounds: it
/// leaves at the end of its time slice, at the next turn of a call that waits, or when the disk has answered (`diskwait::BOUND_MS`). A child of
/// `vfork` that still runs in this memory has none: it lets go when it calls `execve` or ends, and Linux would not wait for it, for there the old
/// memory outlives the program. The wait ends with the process, by a `kill`, by Ctrl+C or for want of memory; and every ten seconds the log names
/// each of them and the call it is in (SR11123).
fn replace(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64) -> i64 {
    let now = crate::arch::ms().max(1);
    if info.next(|n| n.as_ref().is_some_and(|n| Some(n.task) != crate::arch::sched::current_id())) {
        return -EAGAIN; // another thread replaces the program, and has asked this one to end
    }
    if !super::thread::exec_kill_others(info) || info.lends() {
        let say = info.next(|n| n.as_mut().is_some_and(|n| {
            if n.asked == 0 {
                (n.asked, n.said) = (now, now);
            }
            now >= n.said + SAY_MS && { n.said = now; true }
        }));
        if say {
            let mut who = String::new();
            super::thread::say_awaited(info, &mut who);
            serial_println!("[linuxabi] execve pid={} waits in_ms={}:{}", info.pid, info.next(|n| n.as_ref().map_or(0, |n| now - n.asked)), who);
        }
        return sys::RETRY;
    }
    let Some(new) = info.next(|n| n.take()) else { return -EAGAIN };
    let New { asked, full, args, envs, pin, img, first, .. } = *new;
    if asked != 0 {
        // They may have changed a page of a mapped file since the first part wrote them home. Nobody is left to tell but the person.
        p.asp.writeback(0, CANON_MAX, Some(&mut crate::fs::diskwait::Wait::new())).tell(&p.principal);
    }
    super::thread::forget_waits(info.pid); // SR11046: their waits for a word at an address that is the new program's now
    info.give_loan_back(); // a child of `vfork` leaves the memory it ran in as it is
    // ---- the old image goes (same PML4, so Task.user_cr3 stays valid) ----
    p.asp.reset();
    super::table::starts(info); // SR11028: a node of its own, for the choice of who ends
    let loader = img.is_none();
    let (full, plan) = match proc::load(p, info, full, img, &pin) {
        Ok(x) => x,
        Err((full, why)) => return no_way_back(p, info, &full, &why, loader),
    };
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let envp: Vec<&str> = envs.iter().map(|s| s.as_str()).collect();
    let sp = match elf::build_stack(&mut p.asp, &plan, &full, &argv, &envp) {
        Ok(s) => s,
        Err(e) => return no_way_back(p, info, &full, e, false),
    };
    p.brk = BRK_BASE;
    p.brk_mapped = BRK_BASE;
    p.mmap_next = MMAP_BASE;
    p.fs_base = 0;
    p.exe = full.clone();
    super::memcard::rename(info, &full);
    p.exe_obj = Some(pin); // PATHAUTH3 R2.4 (SR10269): what `/proc/self/exe` executes
    super::signal::exec_reset(info); // caught signals back to SIG_DFL
    super::thread::becomes_first(info, first); // SR11122: whoever called it
    super::fs_tab_clear(info.pml4);
    super::fpu::exec_reset(info.pml4); // LINUXABI3: the new image starts from the Linux initial x87/SSE state
    for s in p.fds.iter_mut() {
        if s.as_ref().is_some_and(|e| e.cloexec) {
            *s = None;
        }
    }
    unsafe {
        let w = |off: u64, v: u64| *((ktop - off) as *mut u64) = v;
        w(8, sp);
        w(16, sp);
        w(32, plan.entry);
        for off in [40, 48, 56, 64, 72, 80] {
            w(off, 0);
        }
    }
    super::set_frame_args(ktop, [0; 6]); // SELFBUILDMETAL (B367): the new image starts with zero rdi..r9 (glibc's _start reads rdx as rtld_fini)
    serial_println!("[linuxabi] execve pid={} path={} entry={:#x}", info.pid, full, plan.entry);
    0
}

/// The old program is gone and the new one cannot run: the process ends, by SIGSEGV as on Linux when nothing else has ended it. When it was the
/// `loader` that failed, it ends with 127, for on Linux that is a program and has begun. Why, is written to its descriptor 2 in one line, in the
/// words of Linux's loader: to whoever started it all this looks like a crash else (SR11126).
fn no_way_back(p: &LinuxProc, info: &ProcInfo, full: &str, why: &str, loader: bool) -> i64 {
    serial_println!("[linuxabi] execve {}: {}: process {} ends", full, why, info.pid);
    if info.is_ending() {
        return -ENOEXEC;
    }
    // "<who>: needed <library> not found (search: ...)" is the one that a person meets.
    let missing = why.split_once(": needed ").and_then(|w| w.1.split_once(" not found")).map(|w| w.0);
    let line = match missing {
        Some(lib) if loader => alloc::format!("{full}: error while loading shared libraries: {lib}: cannot open shared object file\n"),
        _ if loader => alloc::format!("{full}: error while loading shared libraries: {why}\n"),
        _ => alloc::format!("{full}: {why}\n"),
    };
    if let Some(d) = sys::get(p, 2) {
        sys::write_desc(&d, line.as_bytes(), None, &p.principal); // a pipe that is full does not take it: then the log alone has it
    }
    if loader {
        info.finish(NOT_LOADED);
        if !info.orphan.load(Ordering::Acquire) {
            super::signal::post(info.ppid.load(Ordering::Acquire), 17);
        }
    } else {
        info.killsig.store(11, Ordering::Release);
    }
    info.end(None);
    -ENOEXEC
}
