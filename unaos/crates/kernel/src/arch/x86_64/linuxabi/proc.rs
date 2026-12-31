// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! LINUXABI2 M2 — the process table and the process syscalls (fork, execve, wait4/waitid, kill, pgid, clone).
//!
//! Lock order: a process's own `lp` mutex may be held while taking [`TABLE`]; [`TABLE`] is NEVER held while locking an `lp`
//! (gc and wait4 snapshot the `Arc`s first). Everything wait4/kill/getppid need lives in [`ProcInfo`]'s atomics, so no
//! process ever locks another's `lp` except gc freeing a settled zombie.

use super::{elf, sys, LinuxProc, BRK_BASE, CANON_MAX, MMAP_BASE, TASK_NAME};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

pub use super::table::*;

pub const MAX_PROCS: usize = 16;
#[allow(dead_code)] // SELFBUILD4: fork is copy-on-write (cow.rs); the eager bound is retired
pub const FORK_MAX_PAGES: usize = 16384; // 64 MiB eager-copy bound
const ECHILD: i64 = 10;
const EAGAIN: i64 = 11;
const ENOMEM: i64 = 12;
const EFAULT: i64 = 14;
const EINVAL: i64 = 22;
const ESRCH: i64 = 3;
const ENOENT: i64 = 2;
const ENOEXEC: i64 = 8;
const E2BIG: i64 = 7;
const WNOHANG: u64 = 1;

// ---------------------------------------------------------------------------------------------
// fork / clone
// ---------------------------------------------------------------------------------------------

#[inline]
fn frame_w(ktop: u64, off: u64) -> u64 {
    unsafe { *((ktop - off) as *const u64) }
}

const CLONE_VM: u64 = 0x100;
const CLONE_VFORK: u64 = 0x4000;
/// What `vfork` asks.
pub const VFORK: u64 = CLONE_VM | CLONE_VFORK;

/// `how`: with [`CLONE_VM`] the child runs in the caller's memory until its `execve` or end, with [`CLONE_VFORK`] the calling thread is held as long
/// (`loan.rs`); else it has a copy, and nobody waits.
pub fn fork(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64, child_sp: u64, how: u64) -> i64 {
    match room_for_one() {
        Some(0) => {}
        Some(e) => return -e,
        None => return sys::RETRY,
    }
    if info.is_ending() || waits_for_none(info) {
        return -EAGAIN;
    }
    // SELFBUILD4: copy-on-write — the child SHARES the parent's frames (cow.rs), so the 64 MiB eager bound is gone.
    let Some(mut casp) = (if how & CLONE_VM != 0 { p.asp.lent() } else { p.asp.fork_cow() }) else { return -ENOMEM };
    if !super::fpu::fork_into(casp.pml4) {
        casp.free_frames(); // LINUXABI3: no FP slot for the child — refuse the fork rather than run it without its x87/XMM state
        return -EAGAIN;
    }
    let rip = frame_w(ktop, 32);
    let usp = if child_sp != 0 { child_sp } else { frame_w(ktop, 8) };
    let regs = [
        frame_w(ktop, 40),
        frame_w(ktop, 48),
        frame_w(ktop, 56),
        frame_w(ktop, 64),
        frame_w(ktop, 72),
        frame_w(ktop, 80),
    ];
    let a6 = super::frame_args(ktop); // SELFBUILDMETAL (B367): a fork child returns with the parent's rdi rsi rdx r10 r8 r9 too, as on Linux
    let regs = [regs[0], regs[1], regs[2], regs[3], regs[4], regs[5], a6[0], a6[1], a6[2], a6[3], a6[4], a6[5]];
    let pid = new_pid();
    let kill = Arc::new(crate::arch::sched::KillSwitch::new());
    let fds = p.fds.clone();
    let (brk, brk_mapped, mmap_next, fs_base, cwd, umask) = (p.brk, p.brk_mapped, p.mmap_next, p.fs_base, p.cwd.clone(), p.umask);
    let fs_base = super::fs_tab_get(super::thread::key_for(info.pml4)).unwrap_or(fs_base); // SELFBUILD2: the calling thread's FS
    let exe = p.exe.clone();
    let principal = p.principal.clone(); // PATHAUTH3 R1a: the child acts as its parent's captured principal
    let cinfo = make_info(pid, info.pid, info.pgid.load(Ordering::Acquire), casp, kill.clone(), |asp| LinuxProc {
        asp,
        brk,
        brk_mapped,
        mmap_next,
        fds,
        fs_base,
        cwd,
        umask,
        sleep_until: None,
        exe,
        principal,
        exe_obj: p.exe_obj.clone(), // PATHAUTH3 R2.4: the child runs the same image object
    });
    if how & VFORK != 0 {
        cinfo.borrows((how & CLONE_VM != 0).then(|| info.lender().unwrap_or_else(|| info.clone())));
    }
    let pml4 = cinfo.pml4;
    super::ldso::fork_copy(info.pml4, pml4); // SELFBUILD6: the child inherits the loader's tables (same objects, COW)
    super::fs_tab_set(pml4, fs_base);
    super::push_fork_regs(pml4, &regs);
    super::signal::fork_copy(info, pid); // SELFBUILD2: handlers + mask inherited
    super::remap::fork_copy(info, pid, pml4); // SELFBUILD5: the calling thread's alternate stack is inherited
    if !register(&cinfo, Some(info)) {
        cinfo.give_back(&mut cinfo.lp.lock()); // the run or the parent ended while the child was made (SR10970), or others were first
        return -EAGAIN;
    }
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    let _ = crate::arch::sched::spawn_user_preemptible(TASK_NAME, rip, usp, cpu, pml4, kill);
    FORKS.fetch_add(1, Ordering::AcqRel);
    if how & CLONE_VFORK != 0 {
        info.waits_for(&cinfo); // `call` holds it there
    }
    pid as i64
}

/// `clone(flags, stack, ptid, ctid, tls)`: only the fork-shaped flag sets (and vfork) are honoured.
pub fn clone(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64, a: [u64; 6]) -> i64 {
    const CLONE_THREAD: u64 = 0x10000;
    let flags = a[0];
    if flags & CLONE_THREAD != 0 {
        return super::thread::clone_thread(p, info, ktop, flags, a[1], a[2], a[3], a[4], a); // SELFBUILD2 M1
    }
    if flags & CLONE_VM != 0 && flags & CLONE_VFORK == 0 {
        return -38; // a shared-VM clone that is not a thread (nor vfork): not answered
    }
    let pid = fork(p, info, ktop, a[1], flags & VFORK);
    super::sys2::clone_settid(p, flags, a, pid); // SELFBUILD1: CLONE_PARENT_SETTID / CLONE_CHILD_SETTID (glibc's fork asks for the latter)
    pid
}

// ---------------------------------------------------------------------------------------------
// execve
// ---------------------------------------------------------------------------------------------

/// What the arguments and the environment of a program may take together, each string with its end and its pointer: they
/// lie in the 512 KiB of the stack that a program starts with, and count as its memory (SR10805).
const ARG_BYTES: usize = 384 << 10;

/// The strings at `va`; `left` is what may still be taken.
fn read_strv(p: &LinuxProc, mut va: u64, left: &mut usize) -> Result<Vec<String>, i64> {
    let mut v = Vec::new();
    if va == 0 {
        return Ok(v);
    }
    loop {
        let mut b = [0u8; 8];
        if !p.asp.copy_in(va, &mut b) {
            return Err(-EFAULT);
        }
        let ptr = u64::from_le_bytes(b);
        if ptr == 0 {
            return Ok(v);
        }
        let Some(s) = p.asp.read_cstr(ptr, 32768) else { return Err(-EFAULT) };
        *left = left.checked_sub(s.len() + 9).ok_or(-E2BIG)?;
        v.push(String::from_utf8_lossy(&s).into_owned());
        va += 8;
    }
}

/// What `execve` has found out, once, before it asks the caller's other threads to end (SR11045).
pub struct New {
    /// The task that calls.
    task: u64,
    /// `arch::ms` when it asked the others first, 0 = not yet; and when it was last said that it waits.
    asked: u64,
    said: u64,
    full: String,
    args: Vec<String>,
    envs: Vec<String>,
    pin: crate::fs::openobj::ObjRef,
    /// `None`: a program for the loader.
    img: Option<super::exec::Image>,
}

/// One pass of a system call, under the process's lock. What the call loop asks instead of `sys::handle`.
///
/// `execve` is in two parts. The first, [`execve`], does all that can fail, and changes nothing. What it found is kept, and the second,
/// [`replace`], asks the other threads to end: from there on there is no way back into the old program, whose threads may have held its locks.
/// So the passes that wait for them do nothing else, and what fails after them ends the program, as on Linux (SR11045).
pub fn call(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64, nr: u64, a: [u64; 6]) -> i64 {
    if info.next(|n| n.is_none()) {
        let makes = matches!(nr, 56 | 58 | 435);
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

/// The first part. 0: the new program is kept in `info`; else the errno, and nothing has changed.
pub fn execve(p: &mut LinuxProc, info: &Arc<ProcInfo>, path_va: u64, argv_va: u64, envp_va: u64) -> i64 {
    let mut full = match if super::sys2::is_self_exe(p, path_va) { Ok(p.exe.clone()) } else { sys::resolve(p, sys::AT_FDCWD, path_va) } { // SELFBUILD1: execve("/proc/self/exe") = this image (busybox applets)
        Ok(f) => f,
        Err(e) => return e,
    };
    let mut left = ARG_BYTES;
    let mut args = match read_strv(p, argv_va, &mut left) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let envs = match read_strv(p, envp_va, &mut left) {
        Ok(v) => v,
        Err(e) => return e,
    };
    // PATHAUTH3 R2.4 (SR10269): bind the image object first, as the process's principal. A refusal or an absent image
    // answers here, before anything of this process is torn down. `/proc/self/exe` is the object this image came from.
    let self_exe = super::sys2::is_self_exe(p, path_va) && p.exe_obj.is_some();
    let mut pin = if self_exe {
        p.exe_obj.clone().unwrap()
    } else {
        match super::exec::bind(&full, &p.principal) {
            Ok(x) => x,
            Err(e) => return e,
        }
    };
    if !self_exe {
        if let Err(e) = sys::no_run(&full, &p.principal) {
            return e; // SR10881
        }
    }
    // A script: the program its first line names is run, with the rest of that line, the script's path and the arguments (SR10881).
    let mut named = p.asp.read_cstr(path_va, 4096).map_or_else(|| full.clone(), |s| String::from_utf8_lossy(&s).into_owned());
    for depth in 0.. {
        let (interp, arg) = match super::exec::script(&pin) {
            Ok(None) => break,
            Ok(Some(_)) if depth == 4 => return -40, // ELOOP
            Ok(Some(x)) => x,
            Err(e) => return e,
        };
        let rest = if args.is_empty() { Vec::new() } else { args.split_off(1) };
        args = [Some(interp.clone()), arg, Some(named)].into_iter().flatten().chain(rest).collect();
        full = sys::resolve_str(p, &interp);
        pin = match super::exec::bind(&full, &p.principal) {
            Ok(x) => x,
            Err(e) => return e,
        };
        if let Err(e) = sys::no_run(&full, &p.principal) {
            return e;
        }
        named = interp;
    }
    let dynamic = match super::ldso::wants(&pin) { Ok(d) => d, Err(e) => return e }; // SELFBUILD6: a PT_INTERP program goes through the loader (ldso.rs)
    // SELFBUILD4: read the head only; the image pages in through file VMAs (exec.rs).
    let img = if dynamic { None } else { Some(match super::exec::image(&pin) {
        Ok(v) => v,
        Err(e) if e.contains("-ENOENT") || e.contains("-EISDIR") => return -ENOENT,
        Err(e) if e.contains("-EAGAIN") => return -EAGAIN, // SR10299: busy, and the old image still runs
        Err(e) if e.contains("-EIO") => return -5, // LNXZEROPAGE (SR10336): the disk's error, not a bad program
        Err(_) => return -ENOEXEC,
    }) };
    // LNXZEROPAGE (SR10336): the old image's changed mapped pages go home while there is still a program to tell.
    if info.lender().is_none() && !p.asp.may_go(0, CANON_MAX) {
        return -5;
    }
    if info.is_ending() {
        return -EAGAIN;
    }
    let task = crate::arch::sched::current_id().unwrap_or(0);
    let new = alloc::boxed::Box::new(New { task, asked: 0, said: 0, full, args, envs, pin, img });
    info.next(|n| *n = Some(new));
    0
}

/// So often a line says that `execve` still waits for the other threads.
const SAY_MS: u64 = 10_000;

/// The second part: the caller's other threads end, then the old program does. `RETRY`: not all have left; the lock is given back meanwhile,
/// for some of them need it to leave (SR11042).
///
/// The wait has no bound, and nothing is told to the caller: there is no caller any more to go back to. What it waits for has bounds: a thread leaves
/// at the end of its time slice, at the next turn of a call that waits, or when the disk has answered (`diskwait::BOUND_MS`). The wait ends
/// with the process, by a `kill`, by Ctrl+C or for want of memory.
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
            super::thread::tasks_of(info.pid).say(&mut who);
            serial_println!("[linuxabi] execve pid={} waits for its other threads:{}", info.pid, who);
        }
        return sys::RETRY;
    }
    let Some(new) = info.next(|n| n.take()) else { return -EAGAIN };
    let New { asked, full, args, envs, pin, img, .. } = *new;
    if asked != 0 {
        // They may have changed a page of a mapped file since the first part wrote them home. Nobody is left to tell but the person.
        p.asp.writeback(0, CANON_MAX, Some(&mut crate::fs::diskwait::Wait::new())).tell(&p.principal);
    }
    super::thread::forget_waits(info.pid); // SR11046: their waits for a word at an address that is the new program's now
    info.give_loan_back(p); // a child of `vfork` leaves the memory it ran in as it is
    // ---- the old image goes (same PML4, so Task.user_cr3 stays valid) ----
    p.asp.reset();
    starts(info); // SR11028: a node of its own, for the choice of who ends
    super::ldso::forget(info.pml4); // SELFBUILD6: the old image's loader state
    let (full, plan) = match img {
        Some(img) => {
            super::exec::begin(&img);
            if super::exec::load(&mut p.asp, &img).is_err() {
                return no_way_back(info, &full, "the image did not load");
            }
            (img.full, img.plan)
        }
        None => match super::ldso::load(&mut p.asp, &pin, &p.principal.clone()) {
            Ok(plan) => (full, plan),
            Err(e) => {
                let why = if e.contains("(-EIO)") { super::vm::Refuse::Io.sentence() } else if e.contains("(-EAGAIN)") { super::vm::Refuse::Busy.sentence() } else { None };
                if let Some(t) = why {
                    super::fd::out_push(t.as_bytes()); // LNXZEROPAGE (SR10336): the program cannot be told any more; the person is
                }
                return no_way_back(info, &full, &e);
            }
        },
    };
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let envp: Vec<&str> = envs.iter().map(|s| s.as_str()).collect();
    let sp = match elf::build_stack(&mut p.asp, &plan, &full, &argv, &envp) {
        Ok(s) => s,
        Err(e) => return no_way_back(info, &full, e),
    };
    p.brk = BRK_BASE;
    p.brk_mapped = BRK_BASE;
    p.mmap_next = MMAP_BASE;
    p.fs_base = 0;
    p.exe = full.clone();
    super::memcard::rename(info, &full);
    p.exe_obj = Some(pin); // PATHAUTH3 R2.4 (SR10269): what `/proc/self/exe` executes
    super::fs_tab_clear(super::thread::key_for(info.pml4)); // SELFBUILD2: the calling thread's key
    super::signal::exec_reset(info); // caught signals back to SIG_DFL
    super::fpu::exec_reset(); // LINUXABI3: the new image starts from the Linux initial x87/SSE state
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

/// The old program is gone and the new one cannot run: the process ends, by SIGSEGV as on Linux when nothing else has ended it.
fn no_way_back(info: &ProcInfo, full: &str, why: &str) -> i64 {
    serial_println!("[linuxabi] execve {}: {}: process {} ends", full, why, info.pid);
    if !info.is_ending() {
        info.killsig.store(11, Ordering::Release);
    }
    info.end(None);
    -ENOEXEC
}

// ---------------------------------------------------------------------------------------------
// wait / kill / ids
// ---------------------------------------------------------------------------------------------

pub fn wait4(p: &mut LinuxProc, me: &Arc<ProcInfo>, pid: i64, status_va: u64, options: u64) -> i64 {
    let (any, z) = child(me, pid);
    if !any {
        return -ECHILD;
    }
    if let Some((pid, st)) = z {
        let st = (st as i32).to_le_bytes();
        if status_va != 0 && !p.asp.copy_out(status_va, &st, false) {
            return -EFAULT;
        }
        reap(pid);
        return pid as i64;
    }
    if options & WNOHANG != 0 {
        0
    } else {
        sys::RETRY
    }
}

pub fn waitid(p: &mut LinuxProc, me: &Arc<ProcInfo>, idtype: u64, id: u64, infop: u64, options: u64) -> i64 {
    let sel = match idtype {
        0 => -1,
        1 => id as i64,
        2 => -(id as i64),
        _ => return -EINVAL,
    };
    let (any, z) = child(me, sel);
    if !any {
        return -ECHILD;
    }
    if let Some((pid, st)) = z {
        let mut si = [0u8; 128];
        si[0..4].copy_from_slice(&17i32.to_le_bytes()); // SIGCHLD
        let (code, status) = if st >= 256 || st == 0 { (1i32, (st >> 8) as i32) } else { (2i32, st as i32) };
        si[8..12].copy_from_slice(&code.to_le_bytes()); // CLD_EXITED / CLD_KILLED
        si[16..20].copy_from_slice(&pid.to_le_bytes());
        si[24..28].copy_from_slice(&status.to_le_bytes());
        if infop != 0 && !p.asp.copy_out(infop, &si, false) {
            return -EFAULT;
        }
        if options & 0x0100_0000 == 0 {
            reap(pid); // not WNOWAIT
        }
        return 0;
    }
    if options & WNOHANG != 0 {
        if infop != 0 {
            let _ = p.asp.copy_out(infop, &[0u8; 128], false);
        }
        0
    } else {
        sys::RETRY
    }
}

/// Does this signal end a program that does nothing about it?
pub(super) fn fatal_sig(sig: u64) -> bool {
    !matches!(sig, 0 | 17 | 18 | 19 | 20 | 21 | 22 | 23 | 28)
}

pub fn kill(me: &Arc<ProcInfo>, pid: i64, sig: u64) -> i64 {
    if sig > 64 {
        return -EINVAL;
    }
    let targets: Vec<Arc<ProcInfo>> = if pid > 0 {
        match find(pid as u32).or_else(|| super::thread::tgid_of(pid as u32).and_then(find)) { // SELFBUILD2: a tid names its process
            Some(t) if t.is_live() => alloc::vec![t],
            _ => return -ESRCH,
        }
    } else if pid == 0 || pid < -1 {
        let g = if pid == 0 { me.pgid.load(Ordering::Acquire) as i64 } else { -pid };
        snapshot().into_iter().filter(|i| i.is_live() && i.pgid.load(Ordering::Acquire) as i64 == g).collect()
    } else {
        snapshot().into_iter().filter(|i| i.is_live() && i.pid != me.pid && i.pid != 1).collect()
    };
    if targets.is_empty() {
        return -ESRCH;
    }
    for t in targets {
        if super::signal::post(t.pid, sig) {
            continue; // SELFBUILD2 M3: caught (queued for its handler) or ignored — not the default action
        }
        if sig != 0 && fatal_sig(sig) {
            t.killsig.store(sig as u32, Ordering::Release);
            t.end(None); // every task of it, at its next kill boundary; gc turns it into a signalled zombie
        }
    }
    0
}

/// `tgkill` / `tkill`: a caught signal goes to THAT thread (rustc ends its own jobserver thread's `read` so); a default action
/// takes the whole process, as on Linux.
pub fn tgkill(me: &Arc<ProcInfo>, tgid: Option<u32>, tid: u32, sig: u64) -> i64 {
    let pid = super::thread::tgid_of(tid).or_else(|| find(tid).map(|t| t.pid));
    match pid {
        _ if sig > 64 || tid == 0 => -EINVAL,
        Some(pid) if tgid.is_none_or(|g| g == pid) => {
            if super::signal::post_to(pid, Some(tid), sig) { 0 } else { kill(me, pid as i64, sig) }
        }
        _ => -ESRCH,
    }
}

pub fn getpgid(me: &Arc<ProcInfo>, pid: u64) -> i64 {
    if pid == 0 || pid as u32 == me.pid {
        return me.pgid.load(Ordering::Acquire) as i64;
    }
    match find(pid as u32) {
        Some(t) => t.pgid.load(Ordering::Acquire) as i64,
        None => dead_group(pid as u32).map_or(-ESRCH, |g| g as i64),
    }
}
